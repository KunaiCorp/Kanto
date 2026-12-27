// Double-press detector for Ctrl (pure logic, testable without Windows)
// D15 rule: two "clean" Ctrl presses (no other key, held <= MaxHold ms)
// separated by <= MaxGap ms (release of the 1st → release of the 2nd).

pub struct DoubleCtrl {
    pub MaxHold: u32,
    pub MaxGap: u32,
    CtrlDown: bool,
    DownAt: u32,
    Dirty: bool,
    LastTap: Option<u32>,
}

pub enum Key {
    CtrlDown,
    CtrlUp,
    OtherDown,
}

impl DoubleCtrl {
    pub fn new(MaxHold: u32, MaxGap: u32) -> Self {
        Self { MaxHold, MaxGap, CtrlDown: false, DownAt: 0, Dirty: false, LastTap: None }
    }

    /// Returns true when a double Ctrl is recognized. `T` = timestamp in ms (KBDLLHOOKSTRUCT.time).
    pub fn Feed(&mut self, K: Key, T: u32) -> bool {
        match K {
            Key::CtrlDown => {
                // auto-repeat sends successive "down" events: ignore them
                if !self.CtrlDown {
                    self.CtrlDown = true;
                    self.DownAt = T;
                    self.Dirty = false;
                }
                false
            }
            Key::CtrlUp => {
                let Clean = self.CtrlDown && !self.Dirty && T.wrapping_sub(self.DownAt) <= self.MaxHold;
                self.CtrlDown = false;
                self.Dirty = false;
                if !Clean {
                    self.LastTap = None;
                    return false;
                }
                match self.LastTap {
                    Some(L) if T.wrapping_sub(L) <= self.MaxGap => {
                        self.LastTap = None;
                        true
                    }
                    _ => {
                        self.LastTap = Some(T);
                        false
                    }
                }
            }
            Key::OtherDown => {
                if self.CtrlDown {
                    self.Dirty = true;
                }
                self.LastTap = None;
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn Run(Seq: &[(Key, u32)]) -> u32 {
        let mut D = DoubleCtrl::new(300, 400);
        let mut N = 0;
        for (K, T) in Seq {
            let K = match K { Key::CtrlDown => Key::CtrlDown, Key::CtrlUp => Key::CtrlUp, Key::OtherDown => Key::OtherDown };
            if D.Feed(K, *T) { N += 1; }
        }
        N
    }
    #[test]
    fn DoubleTapDetected() {
        assert_eq!(Run(&[(Key::CtrlDown, 0), (Key::CtrlUp, 60), (Key::CtrlDown, 150), (Key::CtrlUp, 210)]), 1);
    }
    #[test]
    fn SlowDoubleIgnored() {
        assert_eq!(Run(&[(Key::CtrlDown, 0), (Key::CtrlUp, 60), (Key::CtrlDown, 600), (Key::CtrlUp, 660)]), 0);
    }
    #[test]
    fn CtrlCThenCtrlIgnored() {
        assert_eq!(Run(&[(Key::CtrlDown, 0), (Key::OtherDown, 40), (Key::CtrlUp, 90), (Key::CtrlDown, 150), (Key::CtrlUp, 200)]), 0);
    }
    #[test]
    fn LongHoldIgnored() {
        assert_eq!(Run(&[(Key::CtrlDown, 0), (Key::CtrlUp, 500), (Key::CtrlDown, 600), (Key::CtrlUp, 650)]), 0);
    }
    #[test]
    fn AutoRepeatDoesNotResetHold() {
        assert_eq!(Run(&[(Key::CtrlDown, 0), (Key::CtrlDown, 250), (Key::CtrlDown, 280), (Key::CtrlUp, 450), (Key::CtrlDown, 500), (Key::CtrlUp, 550)]), 0);
    }
    #[test]
    fn TripleTapFiresOnce() {
        assert_eq!(Run(&[(Key::CtrlDown, 0), (Key::CtrlUp, 50), (Key::CtrlDown, 100), (Key::CtrlUp, 150), (Key::CtrlDown, 200), (Key::CtrlUp, 250)]), 1);
    }
    #[test]
    fn KeyBetweenTapsCancels() {
        assert_eq!(Run(&[(Key::CtrlDown, 0), (Key::CtrlUp, 50), (Key::OtherDown, 100), (Key::CtrlDown, 150), (Key::CtrlUp, 200)]), 0);
    }
}
