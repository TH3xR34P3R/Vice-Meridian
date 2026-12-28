//! Optional pause-screen action. Read physical controllers before scripted input or remapping.
use std::time::{Duration, Instant};

#[derive(Default)]
struct Hold {
    last: Option<Instant>,
    visible: bool,
    ready: bool,
    source: Option<usize>,
    since: Option<Instant>,
    shown: Option<u8>,
}

impl Hold {
    fn sample(&mut self, now: Instant, visible: bool, pressed: Option<usize>) -> (Option<u8>, bool) {
        let gap = self.last.is_some_and(|t| now.saturating_duration_since(t) > Duration::from_millis(350));
        self.last = Some(now);
        if !visible || !self.visible || gap {
            self.ready = false;
            self.since = None;
        }
        self.visible = visible;
        if !visible { return (None, false); }
        if pressed.is_none() {
            self.ready = true;
            self.since = None;
            self.source = None;
        }
        if !self.ready || pressed.is_none() { return (Some(0), false); }
        if self.source != pressed {
            self.source = pressed;
            self.since = Some(now);
        }
        let ms = now.saturating_duration_since(*self.since.get_or_insert(now)).as_millis();
        let done = ms >= 2000;
        if done { self.ready = false; }
        (Some(((ms / 100).min(20) * 5) as u8), done)
    }
}

#[cfg(not(test))]
pub(super) fn poll(focused: bool, keys: &[super::KeyState], pads: &[Option<super::PadState>], hid: Option<super::PadState>) {
    use super::{LEFT_STICK, RIGHT_STICK};
    use std::sync::Mutex;
    static GATE: std::sync::LazyLock<Mutex<Hold>> = std::sync::LazyLock::new(Default::default);
    let mut gate = GATE.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if !gate.visible && gate.last.is_some_and(|last| now.saturating_duration_since(last) < Duration::from_millis(120)) { return; }
    let visible = focused && crate::mouselook::pause_exit_visible();
    let pressed = if !visible { None }
        else if keys.iter().any(|key| key.virtual_key == 0x23) { Some(0) }
        else { pads.iter().chain([&hid]).position(|p| p.is_some_and(|p| p.buttons == (LEFT_STICK | RIGHT_STICK))).map(|i| i+1) };
    let (show, done) = gate.sample(now, visible, pressed);
    if gate.shown != show {
        gate.shown = show;
        larp_gpu::overlay::pause_exit(show);
    }
    drop(gate);
    if done { crate::modules::lifecycle::end_title("pause menu exit", Box::new(|| {})); }
}

#[cfg(test)]
pub(super) fn poll<T,U>(_:bool,_:&[T],_:&[Option<U>],_:Option<U>) {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_required_then_one_exit() {
        let mut gate=Hold::default();
        let start=Instant::now();
        let mut press=|t,button|gate.sample(start+Duration::from_millis(t),true,button).1;
        for i in 0..25 { assert!(!press(i*100,Some(1))); }
        assert!(!press(2500,None));
        for i in 0..20 { assert!(!press(2600+i*100,Some(1))); }
        assert!(press(4600,Some(1)));
        assert!(!press(4700,Some(1)));
    }
    #[test]
    fn interrupted_holds_cannot_exit() {
        for reason in 0..4 {
            let mut gate=Hold::default();
            let start=Instant::now();
            gate.sample(start,true,None);
            for i in 1..=25 {
                let gap=if reason==0 && i>=15 { 1000 } else { 0 };
                let key=match (reason,i) { (1,15)=>None,(2,15)=>Some(2),_=>Some(0) };
                assert!(!gate.sample(start+Duration::from_millis(100*i+gap),reason!=3 || i!=15,key).1);
            }
        }
    }
}
