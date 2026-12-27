//! Choosing a font family that is really there.
//!
//! GPUI swaps a family it cannot find for one of its own choosing. Arial, for
//! one, is not on most Linux computers, though a font made to the same
//! measurements usually is. These lists say which look-alike to use.

/// Families that may stand in for one another, best first.
const LIKENESS: &[&[&str]] = &[
    &["Arial", "Liberation Sans", "Arimo", "Helvetica", "Nimbus Sans"],
    &["Times New Roman", "Liberation Serif", "Tinos", "Times", "Nimbus Roman"],
    &["Courier New", "Liberation Mono", "Cousine", "Courier", "Nimbus Mono PS"],
    &["Calibri", "Carlito"],
    &["Cambria", "Caladea"],
    &["Georgia", "Gelasio"],
];

/// `wanted` if it is installed, else its nearest likeness, else `last`.
pub fn resolve(wanted: &str, installed: &[String], last: &str) -> String {
    let find = |name: &str| installed.iter().find(|i| i.eq_ignore_ascii_case(name)).cloned();
    find(wanted)
        .or_else(|| {
            let alike = LIKENESS.iter().find(|l| l.iter().any(|n| n.eq_ignore_ascii_case(wanted)))?;
            alike.iter().find_map(|n| find(n))
        })
        .unwrap_or_else(|| last.to_owned())
}

#[cfg(test)]
mod tests {
    use super::resolve;

    #[test]
    fn picks_what_is_there() {
        let have = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(resolve("Arial", &have(&["Inter", "Arial", "Liberation Sans"]), "Inter"), "Arial");
        assert_eq!(resolve("Arial", &have(&["Inter", "Liberation Sans"]), "Inter"), "Liberation Sans");
        assert_eq!(resolve("Arial", &have(&["Inter"]), "Inter"), "Inter");
        assert_eq!(resolve("Nothing", &have(&["Inter"]), "Inter"), "Inter");
    }
}
