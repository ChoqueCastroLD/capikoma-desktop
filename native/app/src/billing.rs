//! Facturación del scan: its Capikoma balance, the top-ups it sent from its earnings in Capibara Traductor (and the
//! operators' adjustments), and what it spent by day and by tool, each day unfolding into its calls. Only for people
//! with `puedeGastar` on the scan; the server adds it up (api/billing), this only says it. Recargar opens Capibara's
//! finance page of the scan; back in the app, the balance is asked again so a new top-up shows within seconds.

use crate::api::{Billing, Scan};
use crate::state::Load;

/// The window's state.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub scan: i64,
    pub name: String,
    /// A Group's (its balance is topped up by Capikoma's operators).
    pub grupo: bool,
    pub load: Load<Billing>,
    /// The day unfolded into its calls.
    pub open: Option<String>,
}

impl View {
    pub fn new(s: &Scan) -> View {
        View { scan: s.id, name: s.nombre.clone(), grupo: s.grupo, load: Load::Loading, open: None }
    }
}

/// How long after Recargar coming back to the app asks for the balance again.
pub const RECARGA_WATCH_MS: u64 = 30 * 60_000;

/// What a top-up is and its conditions, said beside Recargar.
pub const RECARGA_LINE: &str = "Las recargas salen de las ganancias del scan en Capibara Traductor. No se pueden deshacer. Mínimo US$1.";
/// A Group's balance: no card payments yet, Capikoma's operators top it up by hand.
pub const RECARGA_GROUP_LINE: &str = "El saldo de un grupo lo recargan a mano los operadores de Capikoma.";

/// Whether the server's words refuse a paid start for no balance (api.rs `pay::rule`, `NO_BALANCE_JOB`): Recargar goes
/// beside them, wherever they're shown.
pub fn no_balance(said: &str) -> bool {
    said.contains("no tiene saldo de Capikoma") || said.contains("sin saldo de Capikoma")
}

/// Where a price or a charge is said against: `del saldo de Capikoma de Capibara Originals`.
pub fn from_balance(scan: &str) -> String {
    format!("del saldo de Capikoma de {scan}")
}

/// A day as the person reads it: `martes 10 de noviembre`.
pub fn day_said(day: &str) -> String {
    let mut it = day.split('-').filter_map(|x| x.parse::<i64>().ok());
    let (Some(y), Some(m), Some(d)) = (it.next(), it.next(), it.next()) else { return day.to_string() };
    const MONTHS: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
    const DAYS: [&str; 7] = ["jueves", "viernes", "sábado", "domingo", "lunes", "martes", "miércoles"];
    let Some(month) = MONTHS.get((m - 1) as usize) else { return day.to_string() };
    // (days since 1970-01-01, a Thursday: Howard Hinnant's days_from_civil)
    let yy = if m <= 2 { y - 1 } else { y };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    format!("{} {d} de {month}", DAYS[days.rem_euclid(7) as usize])
}

/// This computer's offset from UTC now, in seconds (Lima: -18000): the billing's days and times are the person's own.
pub fn local_offset_secs() -> i64 {
    i64::from(chrono::Local::now().offset().local_minus_utc())
}

/// A moment's hour and minute where the person is, `14:05` (a call's time sits under its day, which the server counts with
/// the same offset).
pub fn time_said(at_ms: u64) -> String {
    time_at(at_ms, local_offset_secs())
}

/// `time_said` at an offset (seconds).
pub fn time_at(at_ms: u64, off: i64) -> String {
    let secs = (at_ms / 1000) as i64 + off;
    let m = secs.rem_euclid(86_400) / 60;
    format!("{:02}:{:02}", m / 60, m % 60)
}

/// A moment's date where the person is, `10/11/2026`.
pub fn date_said(at_ms: u64) -> String {
    date_at(at_ms, local_offset_secs())
}

/// `date_said` at an offset (seconds).
pub fn date_at(at_ms: u64, off: i64) -> String {
    let days = ((at_ms / 1000) as i64 + off).div_euclid(86_400);
    // (civil from days)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{d:02}/{m:02}/{y}")
}

/// A top-up's line: who sent it, or the operator's note.
pub fn topup_said(t: &crate::api::Topup) -> String {
    match (t.recarga, t.by.trim().is_empty()) {
        (true, false) => format!("Recarga de {}", t.by),
        (true, true) => "Recarga".to_string(),
        _ if t.note.trim().is_empty() => "Ajuste de Capikoma".to_string(),
        _ => format!("Ajuste de Capikoma: {}", t.note.trim()),
    }
}

/// A signed amount: `+US$5.00`, `-US$1.00`.
pub fn signed(x: f64) -> String {
    if x < 0.0 { format!("-US${:.2}", -x) } else { format!("+US${x:.2}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_amounts_said_plainly() {
        assert_eq!(day_said("2026-11-10"), "martes 10 de noviembre");
        assert_eq!(day_said("2026-11-08"), "domingo 8 de noviembre");
        assert_eq!(day_said("1970-01-01"), "jueves 1 de enero");
        assert_eq!(day_said("x"), "x");
        assert_eq!(signed(5.0), "+US$5.00");
        assert_eq!(date_at(1_794_312_000_000, 0), "10/11/2026");
        assert_eq!(time_at(1_794_312_000_000, 0), "12:00");
        // (in Lima, UTC-5: a call at 03:30 UTC is 22:30 of the day before)
        assert_eq!((date_at(1_794_281_400_000, -18_000), time_at(1_794_281_400_000, -18_000)), ("09/11/2026".to_string(), "22:30".to_string()));
        assert_eq!((date_at(1_794_281_400_000, 0), time_at(1_794_281_400_000, 0)), ("10/11/2026".to_string(), "03:30".to_string()));
        assert_eq!(signed(-1.0), "-US$1.00");
        assert!(no_balance("No se pudo empezar: Capibara Originals no tiene saldo de Capikoma. Recarga desde las ganancias del scan en Capibara Traductor."));
        assert!(no_balance("El scan se quedó sin saldo de Capikoma antes de este trabajo: recarga desde las ganancias del scan en Capibara Traductor."));
        assert!(!no_balance("No tienes permiso para gastar el saldo de Capikoma de X."));
        assert_eq!(from_balance("Capibara Originals"), "del saldo de Capikoma de Capibara Originals");
        let t = |recarga, by: &str, note: &str| crate::api::Topup { at: 0, by: by.into(), usd: 1.0, note: note.into(), recarga };
        assert_eq!(topup_said(&t(true, "Lucía", "")), "Recarga de Lucía");
        assert_eq!(topup_said(&t(false, "op", "Devolución del capítulo 3")), "Ajuste de Capikoma: Devolución del capítulo 3");
    }
}
