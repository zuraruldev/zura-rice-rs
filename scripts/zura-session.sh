#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"

die() {
    printf 'error: %s\n' "$*" >&2
    exit 1
}

strip_trailing_slashes() {
    local p=$1
    while [[ $p == */ && $p != "/" ]]; do
        p="${p%/}"
    done
    printf '%s' "$p"
}

if [[ ${EUID:-$(id -u)} -eq 0 ]]; then
    die "do not run this script as root"
fi
if [[ -z ${HOME:-} || $HOME != /* ]]; then
    die "HOME must be an absolute path"
fi

HOME_CLEAN="$(strip_trailing_slashes "$HOME")"
CONFIG_HOME="$(strip_trailing_slashes "${XDG_CONFIG_HOME:-$HOME_CLEAN/.config}")"
DATA_HOME="$(strip_trailing_slashes "${XDG_DATA_HOME:-$HOME_CLEAN/.local/share}")"
if [[ $CONFIG_HOME != /* || $DATA_HOME != /* ]]; then
    die "XDG_CONFIG_HOME and XDG_DATA_HOME must be absolute paths"
fi

LOCAL_DIR="$HOME_CLEAN/.local"
BIN_DIR="$LOCAL_DIR/bin"
BIN_PATH="$BIN_DIR/zura-rice-rs"
APP_CONFIG_DIR="$CONFIG_HOME/zura-rice-rs"
APP_CONFIG="$APP_CONFIG_DIR/config.toml"
HYPR_DIR="$CONFIG_HOME/hypr"
HYPR_MAIN="$HYPR_DIR/hyprland.lua"
HYPR_ENTRY="$HYPR_DIR/hyprland-zura-rs.lua"
HYPR_SUBDIR="$HYPR_DIR/zura-rice-rs"
STATE_DIR="$DATA_HOME/zura-rice-rs"
BACKUP_DIR="$STATE_DIR/backup"
BACKUP_HYPR="$BACKUP_DIR/hyprland.lua.quickshell"
STATE_FILE="$STATE_DIR/state.env"
MANAGED_MARKER='-- managed-by: zura-rice-rs'

CLEANUP_PATHS=()
cleanup_temps() {
    local p
    for p in "${CLEANUP_PATHS[@]+"${CLEANUP_PATHS[@]}"}"; do
        [[ -n $p ]] && rm -rf -- "$p" 2>/dev/null || true
    done
}
trap cleanup_temps EXIT

refuse_symlink() {
    local p
    p="$(strip_trailing_slashes "$1")"
    if [[ -L $p ]]; then
        die "refusing to operate on symlink: $p"
    fi
}

check_ancestors() {
    local p
    for p in "$@"; do
        refuse_symlink "$p"
    done
}

sha256_of() {
    local sum
    sum="$(sha256sum -- "$1" | awk '{print $1}')"
    sum="${sum#\\}"
    [[ $sum =~ ^[0-9a-f]{64}$ ]] || die "failed to compute SHA-256 for $1"
    printf '%s' "$sum"
}

sha256_stdin() {
    local sum
    sum="$(sha256sum | awk '{print $1}')"
    [[ $sum =~ ^[0-9a-f]{64}$ ]] || die "failed to compute SHA-256"
    printf '%s' "$sum"
}

ensure_dir() {
    local dir mode existed=0
    dir="$(strip_trailing_slashes "$1")"
    mode=$2
    refuse_symlink "$dir"
    if [[ -d $dir ]]; then
        existed=1
    fi
    mkdir -p -- "$dir"
    refuse_symlink "$dir"
    if [[ $existed -eq 0 ]]; then
        chmod "$mode" -- "$dir"
    fi
}

write_atomic() {
    local dest mode tmp
    dest="$(strip_trailing_slashes "$1")"
    mode=$2
    refuse_symlink "$dest"
    tmp="$(mktemp "${dest}.tmp.XXXXXX")"
    CLEANUP_PATHS+=("$tmp")
    chmod "$mode" -- "$tmp"
    cat >"$tmp"
    mv -fT -- "$tmp" "$dest"
}

copy_atomic() {
    local src dest mode tmp
    src=$1
    dest="$(strip_trailing_slashes "$2")"
    mode=$3
    refuse_symlink "$dest"
    tmp="$(mktemp "${dest}.tmp.XXXXXX")"
    CLEANUP_PATHS+=("$tmp")
    cp -- "$src" "$tmp"
    chmod "$mode" -- "$tmp"
    mv -fT -- "$tmp" "$dest"
}

escape_toml_string() {
    local raw=$1
    if LC_ALL=C grep -q '[[:cntrl:]]' <<<"$raw"; then
        die "path contains control characters"
    fi
    raw="${raw//\\/\\\\}"
    raw="${raw//\"/\\\"}"
    printf '"%s"' "$raw"
}

has_managed_marker() {
    [[ -f $HYPR_MAIN && ! -L $HYPR_MAIN ]] || return 1
    local first_line=""
    IFS= read -r first_line <"$HYPR_MAIN" || true
    [[ $first_line == "$MANAGED_MARKER" ]]
}

managed_hyprland_content() {
    printf '%s\n' \
        "$MANAGED_MARKER" \
        '-- Run scripts/zura-session.sh rollback to restore Quickshell.' \
        'require("hyprland-zura-rs")'
}

STATE_ACTIVE=0
STATE_PREV_EXISTED=0
STATE_BACKUP_SHA256=""
STATE_BACKUP_MODE="644"
STATE_MANAGED_SHA256=""

load_state() {
    STATE_ACTIVE=0
    STATE_PREV_EXISTED=0
    STATE_BACKUP_SHA256=""
    STATE_BACKUP_MODE="644"
    STATE_MANAGED_SHA256=""
    refuse_symlink "$STATE_FILE"
    [[ -f $STATE_FILE ]] || return 0
    local seen_active=0 seen_prev=0 seen_backup=0 seen_mode=0 seen_managed=0
    local key val
    while IFS='=' read -r key val || [[ -n $key ]]; do
        case "$key" in
            ACTIVE)
                [[ $seen_active -eq 0 && $val =~ ^[01]$ ]] || die "invalid ACTIVE in state file"
                STATE_ACTIVE=$val
                seen_active=1
                ;;
            PREV_EXISTED)
                [[ $seen_prev -eq 0 && $val =~ ^[01]$ ]] || die "invalid PREV_EXISTED in state file"
                STATE_PREV_EXISTED=$val
                seen_prev=1
                ;;
            BACKUP_SHA256)
                [[ $seen_backup -eq 0 && $val =~ ^[0-9a-f]{64}$ ]] || die "invalid BACKUP_SHA256 in state file"
                STATE_BACKUP_SHA256=$val
                seen_backup=1
                ;;
            BACKUP_MODE)
                [[ $seen_mode -eq 0 && $val =~ ^[0-7]{3,4}$ ]] || die "invalid BACKUP_MODE in state file"
                STATE_BACKUP_MODE=$val
                seen_mode=1
                ;;
            MANAGED_SHA256)
                [[ $seen_managed -eq 0 && $val =~ ^[0-9a-f]{64}$ ]] || die "invalid MANAGED_SHA256 in state file"
                STATE_MANAGED_SHA256=$val
                seen_managed=1
                ;;
            "" | \#*) ;;
            *) die "unexpected key in state file: $key" ;;
        esac
    done <"$STATE_FILE"
    if [[ $STATE_ACTIVE -eq 1 && -z $STATE_MANAGED_SHA256 ]]; then
        die "state file missing MANAGED_SHA256 for active switch"
    fi
    if [[ $STATE_PREV_EXISTED -eq 1 && -z $STATE_BACKUP_SHA256 ]]; then
        die "state file missing BACKUP_SHA256 for backed-up config"
    fi
}

write_hypr_lua_bundle() {
    check_ancestors "$CONFIG_HOME" "$HYPR_DIR" "$HYPR_SUBDIR"
    ensure_dir "$HYPR_DIR" 755
    ensure_dir "$HYPR_SUBDIR" 700

    write_atomic "$HYPR_SUBDIR/execs.lua" 600 <<'EOF'
-- Managed by zura-rice-rs. Do not hand-edit; regenerate with scripts/zura-session.sh install.
hl.on("hyprland.start", function ()
    hl.exec_cmd('"$HOME/.local/bin/zura-rice-rs" --login')
    hl.exec_cmd("sh -c 'if [ -x /usr/lib/polkit-kde-authentication-agent-1 ]; then exec /usr/lib/polkit-kde-authentication-agent-1; fi'")
    hl.exec_cmd("sh -c 'command -v gnome-keyring-daemon >/dev/null && exec gnome-keyring-daemon --start --components=secrets'")
    hl.exec_cmd("sh -c 'command -v hypridle >/dev/null && exec hypridle'")
    hl.exec_cmd("sh -c 'sleep 1 && dbus-update-activation-environment --systemd WAYLAND_DISPLAY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE'")
    hl.exec_cmd("wl-paste --type text --watch cliphist store")
    hl.exec_cmd("wl-paste --type image --watch cliphist store")
    hl.exec_cmd("hyprctl setcursor Breeze_Light 24")
end)
EOF

    write_atomic "$HYPR_SUBDIR/rules.lua" 600 <<'EOF'
-- Managed by zura-rice-rs layer rules.
hl.layer_rule({ match = { namespace = "zura-edge" }, no_anim = true })
hl.layer_rule({ match = { namespace = "zura-popup" }, no_anim = true })
hl.layer_rule({ match = { namespace = "zura-osd" }, no_anim = true })
hl.layer_rule({ match = { namespace = "zura-search" }, no_anim = true })
hl.layer_rule({ match = { namespace = "zura-settings" }, no_anim = true })
hl.layer_rule({ match = { namespace = "zura-notifications" }, no_anim = true })
hl.layer_rule({ match = { namespace = "zura-sidebar-left" }, animation = "slide left" })
hl.layer_rule({ match = { namespace = "zura-sidebar-right" }, animation = "slide right" })
EOF

    write_atomic "$HYPR_SUBDIR/keybinds.lua" 600 <<'EOF'
-- Managed by zura-rice-rs keybinds. Replaces only Quickshell shell bindings.
local ctl = '"$HOME/.local/bin/zura-rice-rs" ctl --login'

local replace_binds = {
    "SUPER + SUPER_L",
    "SUPER + SUPER_R",
    "SUPER_L",
    "SUPER_R",
    "SUPER + Tab",
    "SUPER + V",
    "SUPER + Period",
    "SUPER + A",
    "SUPER + ALT + A",
    "SUPER + B",
    "SUPER + O",
    "SUPER + N",
    "SUPER + Slash",
    "SUPER + K",
    "SUPER + M",
    "SUPER + G",
    "SUPER + J",
    "CTRL + ALT + Delete",
    "SHIFT + SUPER + ALT + Slash",
    "CTRL + SUPER + T",
    "CTRL + SUPER + ALT + T",
    "CTRL + SUPER + SHIFT + D",
    "CTRL + SUPER + R",
    "CTRL + SUPER + P",
    "SUPER + SHIFT + S",
    "SUPER + SHIFT + C",
    "SUPER + escape",
    "XF86MonBrightnessUp",
    "XF86MonBrightnessDown",
    "XF86AudioRaiseVolume",
    "XF86AudioLowerVolume",
    "XF86AudioMute",
}
for _, combo in ipairs(replace_binds) do
    hl.unbind(combo)
end

hl.bind("SUPER + SUPER_L", hl.dsp.exec_cmd(ctl .. " launcher"), { release = true, description = "zura-rice-rs: Launcher" })
hl.bind("SUPER + SUPER_R", hl.dsp.exec_cmd(ctl .. " launcher"), { release = true })
hl.bind("SUPER + Escape", hl.dsp.exec_cmd(ctl .. " settings"), { description = "zura-rice-rs: Settings" })
hl.bind("CTRL + ALT + Delete", hl.dsp.exec_cmd(ctl .. " session"), { description = "zura-rice-rs: Session" })
hl.bind("SUPER + V", hl.dsp.exec_cmd(ctl .. " clipboard"), { description = "zura-rice-rs: Clipboard" })
hl.bind("SUPER + Period", hl.dsp.exec_cmd(ctl .. " emoji"), { description = "zura-rice-rs: Emoji" })
hl.bind("SUPER + A", hl.dsp.exec_cmd(ctl .. " sidebar-left"), { description = "zura-rice-rs: Left sidebar" })
hl.bind("SUPER + B", hl.dsp.exec_cmd(ctl .. " sidebar-left"))
hl.bind("SUPER + O", hl.dsp.exec_cmd(ctl .. " sidebar-left"))
hl.bind("SUPER + N", hl.dsp.exec_cmd(ctl .. " sidebar-right"), { description = "zura-rice-rs: Right sidebar" })
hl.bind("SUPER + SHIFT + S", hl.dsp.exec_cmd(ctl .. " snip"), { description = "zura-rice-rs: Screen snip" })
hl.bind("SUPER + SHIFT + C", hl.dsp.exec_cmd(ctl .. " color-picker"), { description = "zura-rice-rs: Color picker" })
hl.bind("CTRL + SUPER + T", hl.dsp.exec_cmd(ctl .. " settings"), { description = "zura-rice-rs: Wallpaper settings" })
hl.bind("CTRL + SUPER + R", hl.dsp.exec_cmd("sh -c 'uid=$(id -u); pkill -u \"$uid\" -x zura-rice-rs || true; i=0; while pgrep -u \"$uid\" -x zura-rice-rs >/dev/null 2>&1 && [ $i -lt 30 ]; do sleep 0.1; i=$((i+1)); done; exec \"$HOME/.local/bin/zura-rice-rs\" --login'"), { description = "zura-rice-rs: Restart shell" })

hl.bind("XF86MonBrightnessUp", hl.dsp.exec_cmd(ctl .. " brightness-up"), { locked = true, repeating = true })
hl.bind("XF86MonBrightnessDown", hl.dsp.exec_cmd(ctl .. " brightness-down"), { locked = true, repeating = true })
hl.bind("XF86AudioRaiseVolume", hl.dsp.exec_cmd(ctl .. " volume-up"), { locked = true, repeating = true })
hl.bind("XF86AudioLowerVolume", hl.dsp.exec_cmd(ctl .. " volume-down"), { locked = true, repeating = true })
hl.bind("XF86AudioMute", hl.dsp.exec_cmd(ctl .. " volume-mute"), { locked = true })
EOF

    write_atomic "$HYPR_ENTRY" 600 <<'EOF'
-- Managed by zura-rice-rs.
-- Standalone Hyprland entry that keeps Quickshell files intact while running zura-rice-rs --login.
local home_dir = os.getenv("HOME") or ""
local config_home = os.getenv("XDG_CONFIG_HOME")
if config_home == nil or config_home == "" then
    config_home = home_dir .. "/.config"
end
local hypr_root = config_home .. "/hypr"

local function exists(path)
    local f = io.open(path, "r")
    if f ~= nil then
        io.close(f)
        return true
    end
    return false
end

local function optional_module(mod_name, rel_a, rel_b)
    if exists(hypr_root .. "/" .. rel_a) or (rel_b ~= nil and exists(hypr_root .. "/" .. rel_b)) then
        require(mod_name)
    end
end

optional_module("hyprland.lib", "hyprland/lib.lua", "hyprland/lib/init.lua")
optional_module("hyprland.services", "hyprland/services.lua", "hyprland/services/init.lua")

optional_module("hyprland.env", "hyprland/env.lua")
optional_module("custom.env", "custom/env.lua")

-- Replace Quickshell autostart with zura-rice-rs --login and independent helpers.
require("zura-rice-rs.execs")

optional_module("hyprland.general", "hyprland/general.lua")
optional_module("hyprland.rules", "hyprland/rules.lua")
require("zura-rice-rs.rules")
optional_module("hyprland.colors", "hyprland/colors.lua")
optional_module("hyprland.keybinds", "hyprland/keybinds.lua")

optional_module("custom.execs", "custom/execs.lua")
optional_module("custom.general", "custom/general.lua")
optional_module("custom.rules", "custom/rules.lua")
optional_module("custom.keybinds", "custom/keybinds.lua")

-- Unbind Quickshell shell shortcuts and bind zura-rice-rs ctl --login commands.
require("zura-rice-rs.keybinds")

optional_module("workspaces", "workspaces.lua")
optional_module("monitors", "monitors.lua")
optional_module("hyprland.shellOverrides.main", "hyprland/shellOverrides/main.lua")
EOF
}

cmd_install() {
    local binary="$REPO_ROOT/target/release/zura-rice-rs"
    local wallpaper=""
    while [[ $# -gt 0 ]]; do
        case "$1" in
            --binary)
                [[ $# -ge 2 ]] || die "--binary requires a path"
                binary=$2
                shift 2
                ;;
            --wallpaper)
                [[ $# -ge 2 ]] || die "--wallpaper requires a path"
                wallpaper=$2
                shift 2
                ;;
            *)
                die "unknown install option: $1"
                ;;
        esac
    done

    [[ -f $binary && -x $binary ]] || die "executable binary not found: $binary"
    local wall_toml=""
    if [[ -n $wallpaper ]]; then
        [[ $wallpaper == /* && -f $wallpaper ]] || die "--wallpaper must be an absolute path to an existing file"
        wall_toml="$(escape_toml_string "$wallpaper")"
    fi

    check_ancestors "$LOCAL_DIR" "$BIN_DIR" "$CONFIG_HOME" "$DATA_HOME" "$APP_CONFIG_DIR" "$HYPR_DIR" "$STATE_DIR" "$BACKUP_DIR"
    ensure_dir "$BIN_DIR" 755
    ensure_dir "$APP_CONFIG_DIR" 700
    ensure_dir "$STATE_DIR" 700
    ensure_dir "$BACKUP_DIR" 700

    copy_atomic "$binary" "$BIN_PATH" 755
    write_hypr_lua_bundle

    if [[ ! -e $APP_CONFIG ]]; then
        refuse_symlink "$APP_CONFIG"
        local cfg_body
        if [[ -n $wall_toml ]]; then
            cfg_body="$(printf 'clock_position = [312, 504]\nwallpaper = %s\n# show_audio_toggle = false\n# show_game_mode_toggle = false\n' "$wall_toml")"
        else
            cfg_body="$(printf 'clock_position = [312, 504]\n# wallpaper = "/absolute/path/to/wallpaper.png"\n# show_audio_toggle = false\n# show_game_mode_toggle = false\n')"
        fi
        printf '%s\n' "$cfg_body" | write_atomic "$APP_CONFIG" 600
        printf 'Created %s\n' "$APP_CONFIG"
    else
        printf 'Kept existing %s\n' "$APP_CONFIG"
    fi

    printf 'Staged %s and %s (active Hyprland session unchanged).\n' "$BIN_PATH" "$HYPR_ENTRY"
}

cmd_switch() {
    local skip_verify=0
    while [[ $# -gt 0 ]]; do
        case "$1" in
            --skip-verify) skip_verify=1; shift ;;
            *) die "unknown switch option: $1" ;;
        esac
    done

    check_ancestors "$LOCAL_DIR" "$BIN_DIR" "$BIN_PATH" "$CONFIG_HOME" "$DATA_HOME" "$HYPR_DIR" "$HYPR_MAIN" "$HYPR_ENTRY" "$STATE_DIR" "$BACKUP_DIR" "$STATE_FILE" "$BACKUP_HYPR"
    [[ -f $BIN_PATH && -x $BIN_PATH ]] || die "staged binary missing; run: scripts/zura-session.sh install"
    [[ -f $HYPR_ENTRY ]] || die "staged Hyprland entry missing; run: scripts/zura-session.sh install"

    if [[ $skip_verify -eq 0 ]] && command -v Hyprland >/dev/null 2>&1; then
        local verify_rt verify_out verify_rc=0
        verify_rt="$(mktemp -d "${TMPDIR:-/tmp}/zura-verify.XXXXXX")"
        CLEANUP_PATHS+=("$verify_rt")
        chmod 700 -- "$verify_rt"
        verify_out="$(env -u HYPRLAND_INSTANCE_SIGNATURE -u WAYLAND_DISPLAY -u WAYLAND_SOCKET \
            XDG_RUNTIME_DIR="$verify_rt" Hyprland --verify-config -c "$HYPR_ENTRY" 2>&1)" || verify_rc=$?
        rm -rf -- "$verify_rt"
        if [[ $verify_rc -ne 0 ]]; then
            printf '%s\n' "$verify_out" >&2
            die "Hyprland --verify-config failed for $HYPR_ENTRY"
        fi
        printf '%s\n' "$verify_out" | grep -qx 'config ok' || {
            printf '%s\n' "$verify_out" >&2
            die "Hyprland --verify-config did not report config ok"
        }
    fi

    load_state
    if [[ $STATE_ACTIVE -eq 1 ]] && has_managed_marker; then
        printf 'Already switched to zura-rice-rs.\n'
        return 0
    fi

    ensure_dir "$HYPR_DIR" 755
    ensure_dir "$STATE_DIR" 700
    ensure_dir "$BACKUP_DIR" 700

    local prev_existed=0 backup_sha="" backup_mode="644"
    if [[ -e $HYPR_MAIN ]]; then
        [[ -f $HYPR_MAIN ]] || die "refusing to replace non-regular file: $HYPR_MAIN"
        if has_managed_marker; then
            die "$HYPR_MAIN already carries zura-rice-rs marker without active state; inspect manually"
        fi
        backup_mode="$(stat -c '%a' -- "$HYPR_MAIN")"
        copy_atomic "$HYPR_MAIN" "$BACKUP_HYPR" 600
        backup_sha="$(sha256_of "$BACKUP_HYPR")"
        prev_existed=1
    elif [[ -e $BACKUP_HYPR ]]; then
        die "unexpected leftover backup exists without active state: $BACKUP_HYPR"
    fi

    local managed_body managed_sha
    managed_body="$(managed_hyprland_content)"
    managed_sha="$(printf '%s\n' "$managed_body" | sha256_stdin)"

    # Persist state BEFORE swapping hyprland.lua so an interrupted switch can never lose backup metadata.
    {
        printf 'ACTIVE=1\n'
        printf 'PREV_EXISTED=%s\n' "$prev_existed"
        if [[ -n $backup_sha ]]; then
            printf 'BACKUP_SHA256=%s\n' "$backup_sha"
            printf 'BACKUP_MODE=%s\n' "$backup_mode"
        fi
        printf 'MANAGED_SHA256=%s\n' "$managed_sha"
    } | write_atomic "$STATE_FILE" 600

    printf '%s\n' "$managed_body" | write_atomic "$HYPR_MAIN" 644

    printf 'Switched %s to zura-rice-rs.\n' "$HYPR_MAIN"
    printf 'Log out and log back in to start zura-rice-rs --login.\n'
    printf 'To restore Quickshell at any time, run: %s rollback\n' "$0"
}

cmd_rollback() {
    local force=0
    while [[ $# -gt 0 ]]; do
        case "$1" in
            --force) force=1; shift ;;
            *) die "unknown rollback option: $1" ;;
        esac
    done

    check_ancestors "$CONFIG_HOME" "$DATA_HOME" "$HYPR_DIR" "$HYPR_MAIN" "$STATE_DIR" "$BACKUP_DIR" "$STATE_FILE" "$BACKUP_HYPR"
    load_state

    if [[ $STATE_ACTIVE -eq 0 ]] && ! has_managed_marker; then
        printf 'Already using Quickshell (zura-rice-rs switch is not active).\n'
        return 0
    fi

    if [[ $STATE_ACTIVE -eq 0 ]] && has_managed_marker; then
        die "$HYPR_MAIN has zura-rice-rs marker but state.env is missing; inspect $BACKUP_HYPR before modifying"
    fi

    if [[ -f $HYPR_MAIN && $force -eq 0 ]]; then
        if ! has_managed_marker; then
            die "$HYPR_MAIN was edited manually; pass --force to overwrite with backup"
        fi
        if [[ "$(sha256_of "$HYPR_MAIN")" != "$STATE_MANAGED_SHA256" ]]; then
            die "$HYPR_MAIN differs from managed checksum; pass --force to overwrite with backup"
        fi
    fi

    if [[ $STATE_PREV_EXISTED -eq 1 ]]; then
        [[ -f $BACKUP_HYPR && ! -L $BACKUP_HYPR ]] || die "backup file missing: $BACKUP_HYPR"
        if [[ "$(sha256_of "$BACKUP_HYPR")" != "$STATE_BACKUP_SHA256" ]]; then
            die "backup checksum mismatch: $BACKUP_HYPR"
        fi
        copy_atomic "$BACKUP_HYPR" "$HYPR_MAIN" "$STATE_BACKUP_MODE"
        rm -f -- "$BACKUP_HYPR"
    else
        if [[ -e $BACKUP_HYPR ]]; then
            die "refusing to delete $HYPR_MAIN while backup exists at $BACKUP_HYPR"
        fi
        if [[ -f $HYPR_MAIN ]]; then
            rm -f -- "$HYPR_MAIN"
        fi
    fi

    rm -f -- "$STATE_FILE"
    printf 'Restored Quickshell Hyprland configuration (%s).\n' "$HYPR_MAIN"
}

cmd_uninstall() {
    local purge=0 force=0
    while [[ $# -gt 0 ]]; do
        case "$1" in
            --purge) purge=1; shift ;;
            --force) force=1; shift ;;
            *) die "unknown uninstall option: $1" ;;
        esac
    done

    check_ancestors "$LOCAL_DIR" "$BIN_DIR" "$BIN_PATH" "$CONFIG_HOME" "$DATA_HOME" "$HYPR_DIR" "$HYPR_ENTRY" "$HYPR_SUBDIR" "$STATE_DIR" "$BACKUP_DIR" "$STATE_FILE" "$BACKUP_HYPR"
    load_state
    if [[ $STATE_ACTIVE -eq 1 ]] || has_managed_marker; then
        if [[ $force -eq 1 ]]; then
            cmd_rollback --force
        else
            cmd_rollback
        fi
    elif [[ -e $BACKUP_HYPR && $force -eq 0 ]]; then
        die "backup file exists while switch is inactive ($BACKUP_HYPR); inspect or pass --force"
    fi

    rm -f -- "$BIN_PATH" "$HYPR_ENTRY"
    rm -rf -- "$HYPR_SUBDIR" "$STATE_DIR"

    if [[ $purge -eq 1 ]]; then
        refuse_symlink "$APP_CONFIG_DIR"
        rm -rf -- "$APP_CONFIG_DIR"
        printf 'Uninstalled zura-rice-rs and purged %s.\n' "$APP_CONFIG_DIR"
    else
        printf 'Uninstalled zura-rice-rs (preserved %s).\n' "$APP_CONFIG_DIR"
    fi
}

cmd_status() {
    load_state
    local mode="quickshell" backup_state="none"
    if has_managed_marker; then
        mode="zura-rice-rs"
    elif [[ $STATE_ACTIVE -eq 1 ]]; then
        mode="custom"
    fi
    if [[ -f $BACKUP_HYPR && ! -L $BACKUP_HYPR ]]; then
        if [[ -n $STATE_BACKUP_SHA256 ]]; then
            if [[ "$(sha256_of "$BACKUP_HYPR")" == "$STATE_BACKUP_SHA256" ]]; then
                backup_state="verified"
            else
                backup_state="mismatch"
            fi
        else
            backup_state="present"
        fi
    fi
    printf 'mode=%s\n' "$mode"
    printf 'binary=%s\n' "$([[ -x $BIN_PATH && ! -L $BIN_PATH ]] && echo installed || echo missing)"
    printf 'config=%s\n' "$([[ -f $APP_CONFIG && ! -L $APP_CONFIG ]] && echo present || echo missing)"
    printf 'hypr_entry=%s\n' "$([[ -f $HYPR_ENTRY && ! -L $HYPR_ENTRY ]] && echo present || echo missing)"
    printf 'backup=%s\n' "$backup_state"
}

usage() {
    cat <<'EOF'
Usage: scripts/zura-session.sh <command> [options]

Commands:
  install [--binary PATH] [--wallpaper PATH]
      Stage ~/.local/bin/zura-rice-rs, ~/.config/zura-rice-rs/config.toml (if absent),
      and ~/.config/hypr/hyprland-zura-rs.lua without changing active hyprland.lua.
  switch [--skip-verify]
      Verify hyprland-zura-rs.lua, back up hyprland.lua verbatim, and switch to zura-rice-rs.
  rollback [--force]
      Restore the backed-up Quickshell hyprland.lua byte-for-byte.
  uninstall [--purge] [--force]
      Roll back if active and remove only Rust-owned files (keeps ~/.config/zura-rice-rs unless --purge).
  status
      Report staged files, backup integrity, and active Hyprland mode.
EOF
}

case "${1:-}" in
    install) shift; cmd_install "$@" ;;
    switch) shift; cmd_switch "$@" ;;
    rollback) shift; cmd_rollback "$@" ;;
    uninstall) shift; cmd_uninstall "$@" ;;
    status) shift; cmd_status "$@" ;;
    -h | --help | help | "") usage ;;
    *) die "unknown command: $1 (run --help)" ;;
esac
