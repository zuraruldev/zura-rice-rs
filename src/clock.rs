use chrono::NaiveDateTime;
#[derive(Debug, Clone, PartialEq)]
pub struct ClockFace {
    pub time: String,
    pub date: String,
}
impl ClockFace {
    pub fn at(now: NaiveDateTime) -> Self {
        Self {
            time: now.format("%H:%M").to_string(),
            date: now.format("%a · %d %b").to_string().to_uppercase(),
        }
    }
}
pub fn clamp_position((x, y): (u32, u32), (w, h): (u32, u32), (sw, sh): (u32, u32)) -> (u32, u32) {
    (x.min(sw.saturating_sub(w)), y.min(sh.saturating_sub(h)))
}

pub fn ticks() -> impl iced::futures::Stream<Item = ClockFace> {
    use iced::futures::SinkExt;
    iced::stream::channel(1, async |mut out| {
        loop {
            let now = chrono::Local::now();
            if out.send(ClockFace::at(now.naive_local())).await.is_err() {
                return;
            }
            if let Err(err) = next_tick(now.timestamp()).await {
                eprintln!("wall clock timer: {err}");
                tokio::time::sleep(std::time::Duration::from_secs(
                    60 - now.timestamp().rem_euclid(60) as u64,
                ))
                .await;
            }
        }
    })
}
async fn next_tick(now: i64) -> std::io::Result<()> {
    use rustix::time::*;
    let fd = timerfd_create(
        TimerfdClockId::Realtime,
        TimerfdFlags::NONBLOCK | TimerfdFlags::CLOEXEC,
    )?;
    let spec = Itimerspec {
        it_interval: Timespec::default(),
        it_value: Timespec {
            tv_sec: now + 60 - now.rem_euclid(60),
            tv_nsec: 0,
        },
    };
    timerfd_settime(
        &fd,
        TimerfdTimerFlags::ABSTIME | TimerfdTimerFlags::CANCEL_ON_SET,
        &spec,
    )?;
    // Readiness also wakes us after a wall-clock discontinuity. Recompute from local time.
    // SAFETY: registration takes sole ownership of the live timerfd; it is never reassigned or closed here.
    let clock = unsafe { tokio::io::unix::AsyncFd::register(fd) }.map_err(std::io::Error::other)?;
    let _ready = clock.readable().await?;
    Ok(())
}
