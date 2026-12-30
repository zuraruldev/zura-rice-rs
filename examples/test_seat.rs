//! Keep a pointer capability present on the otherwise inputless headless seat,
//! and optionally drive pointer motion/clicks via stdin lines (`move x y`, `press btn`, `release btn`).
use std::io::BufRead;
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_pointer::ButtonState, wl_registry},
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1 as Manager,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as Pointer,
};
struct Seat;
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Seat {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Seat: ignore Manager);
delegate_noop!(Seat: ignore Pointer);
fn main() -> Result<(), Box<dyn std::error::Error>> {
    zura_rice_rs::session::Session::preflight()?;
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Seat>(&conn)?;
    let manager: Manager = globals.bind(&queue.handle(), 1..=2, ())?;
    let pointer = manager.create_virtual_pointer(None, &queue.handle(), ());
    queue.roundtrip(&mut Seat)?;
    println!("ready");
    let mut ts: u32 = 1;
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let line = line?;
        let parts: Vec<&str> = line.split_whitespace().collect();
        match parts.as_slice() {
            [] => break,
            ["move", x, y] => {
                pointer.motion_absolute(ts, x.parse()?, y.parse()?, 1920, 1080);
                pointer.frame();
                ts = ts.wrapping_add(10);
                queue.roundtrip(&mut Seat)?;
                println!("ok");
            }
            ["press", btn] => {
                pointer.button(ts, btn.parse()?, ButtonState::Pressed);
                pointer.frame();
                ts = ts.wrapping_add(10);
                queue.roundtrip(&mut Seat)?;
                println!("ok");
            }
            ["release", btn] => {
                pointer.button(ts, btn.parse()?, ButtonState::Released);
                pointer.frame();
                ts = ts.wrapping_add(10);
                queue.roundtrip(&mut Seat)?;
                println!("ok");
            }
            _ => return Err(format!("unknown seat command: {line}").into()),
        }
    }
    Ok(())
}
