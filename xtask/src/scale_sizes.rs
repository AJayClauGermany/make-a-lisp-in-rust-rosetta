//! Workload names of the form `scale/<what>/<size>`, as `mal_bench::scale`
//! makes them.

use crate::Result;

/// What the workloads at growing sizes start with; `mal_bench::scale::PREFIX`.
const PREFIX: &str = "scale/";

/// Whether this is a workload at one of several sizes.
pub fn is_scale(workload: &str) -> bool {
    workload.starts_with(PREFIX)
}

/// The size of the input, in elements.
pub fn elements(workload: &str) -> Result<f64> {
    size(workload)
        .and_then(|(_, size)| size.parse().ok())
        .ok_or_else(|| format!("workload `{workload}` does not end in a size").into())
}

/// `scale/get/64` is `("scale/get", "64")`.
pub fn size(workload: &str) -> Option<(&str, &str)> {
    workload
        .rsplit_once('/')
        .filter(|(_, size)| size.parse::<u32>().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_carry_their_size() {
        assert_eq!(PREFIX, mal_bench::scale::PREFIX);
        assert!(is_scale("scale/get/64") && !is_scale("get-local/64"));
        assert!((elements("scale/get/64").unwrap() - 64.0).abs() < 1e-9);
        assert!(elements("scale/get").is_err());
    }
}
