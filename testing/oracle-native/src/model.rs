/*
 * @file model.rs
 * @brief Which processor this machine has.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Which processor this machine has.

/// @brief Describes the processor.
///
/// @param cpuinfo Contents of `/proc/cpuinfo`.
///
/// @return The vendor, the family, the model, the stepping and the name of the
/// first one. If addresses have 57 bits, that is added, because it changes
/// which ones are canonical.
pub fn describe(cpuinfo: &str) -> String {
    let field = |name: &str| {
        cpuinfo
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(key, _)| key.trim() == name)
            .map_or("unknown", |(_, value)| value.trim())
    };
    let wide = field("flags").split(' ').any(|flag| flag == "la57");
    format!(
        "{}, family {}, model {}, stepping {}, {}{}",
        field("vendor_id"),
        field("cpu family"),
        field("model"),
        field("stepping"),
        field("model name"),
        if wide { ", 57-bit addresses" } else { "" }
    )
}

#[cfg(test)]
mod tests {
    use super::describe;

    #[test]
    fn the_first_processor_is_described() {
        let text = "processor\t: 0\nvendor_id\t: GenuineIntel\ncpu family\t: 6\nmodel\t\t: 106\n\
                    model name\t: Some CPU @ 2 GHz\nstepping\t: 6\nflags\t\t: fpu la57\n\n\
                    processor\t: 1\nvendor_id\t: Other\n";
        assert_eq!(
            describe(text),
            "GenuineIntel, family 6, model 106, stepping 6, Some CPU @ 2 GHz, 57-bit addresses"
        );
        assert!(describe("").starts_with("unknown, family unknown"));
    }
}
