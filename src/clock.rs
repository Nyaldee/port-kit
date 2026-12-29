//! Le temps : la cadence fixe d'un jeu, et l'heure locale.

#[cfg(not(windows))]
pub use unix::local_time;
#[cfg(windows)]
pub use windows::local_time;

/// Rattrapage maximal après un blocage, en secondes.
const MAX_CATCH_UP: f64 = 0.25;

/// La cadence fixe : combien d'images du jeu sont dues à chaque passage.
pub struct Pace {
    last: f64,
    pending: f64,
}

impl Default for Pace {
    fn default() -> Pace {
        Pace::new()
    }
}

impl Pace {
    pub fn new() -> Pace {
        Pace { last: miniquad::date::now(), pending: 0.0 }
    }

    /// Les images à jouer depuis le dernier appel, `frame` étant la durée
    /// d'une image en secondes.
    pub fn frames(&mut self, frame: f64) -> u32 {
        let now = miniquad::date::now();
        let elapsed = now - self.last;
        self.last = now;
        self.due(elapsed, frame)
    }

    fn due(&mut self, elapsed: f64, frame: f64) -> u32 {
        self.pending = (self.pending + elapsed).min(MAX_CATCH_UP);
        let mut n = 0;
        while self.pending >= frame {
            self.pending -= frame;
            n += 1;
        }
        n
    }
}

#[cfg(not(windows))]
mod unix {
    /// struct tm de la bibliothèque C.
    #[repr(C)]
    #[derive(Default)]
    struct Tm {
        sec: i32,
        min: i32,
        hour: i32,
        mday: i32,
        mon: i32,
        year: i32,
        wday: i32,
        yday: i32,
        isdst: i32,
        gmtoff: i64,
        zone: usize,
    }

    unsafe extern "C" {
        fn time(t: *mut i64) -> i64;
        fn localtime_r(t: *const i64, tm: *mut Tm) -> *mut Tm;
    }

    /// L'heure locale : année, mois, jour, heure, minute.
    pub fn local_time() -> [i32; 5] {
        let mut tm = Tm::default();
        // SAFETY : time et localtime_r n'écrivent que dans les variables
        // données.
        unsafe {
            let now = time(std::ptr::null_mut());
            localtime_r(&now, &mut tm);
        }
        [tm.year + 1900, tm.mon + 1, tm.mday, tm.hour, tm.min]
    }
}

#[cfg(windows)]
mod windows {
    /// SYSTEMTIME.
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(time: *mut SystemTime);
    }

    /// L'heure locale : année, mois, jour, heure, minute.
    pub fn local_time() -> [i32; 5] {
        let mut t = SystemTime::default();
        // SAFETY : GetLocalTime remplit la structure donnée.
        unsafe { GetLocalTime(&mut t) };
        [t.year, t.month, t.day, t.hour, t.minute].map(i32::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_cadence_garde_le_reste_et_borne_le_rattrapage() {
        let mut pace = Pace { last: 0.0, pending: 0.0 };
        assert_eq!(pace.due(0.025, 0.02), 1);
        assert_eq!(pace.due(0.016, 0.02), 1, "le reste du passage précédent compte");
        assert_eq!(pace.due(10.0, 0.1), 2);
    }

    #[test]
    fn l_heure_locale_est_une_date() {
        let [year, month, day, hour, minute] = local_time();
        assert!(year >= 2026 && (1..=12).contains(&month) && (1..=31).contains(&day) && (0..24).contains(&hour) && (0..60).contains(&minute));
    }
}
