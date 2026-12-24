//! The `fs-err` files: `std::fs` with errors that say what was attempted.

use std::io;

use mal_traits::parts::Files;
use mal_traits::{CrateRef, part_row};

/// Reads files through `fs-err`.
#[derive(Debug, Clone, Copy, Default)]
pub struct FsErrFiles;

part_row! {
    FsErrFiles: Files, "fs-err",
    &[CrateRef::new("fs-err", "3.3.3", "https://github.com/andrewhickman/fs-err")],
    "std::fs whose errors name the operation and the path"
}

impl Files for FsErrFiles {
    fn read_to_string(&self, path: &str) -> io::Result<String> {
        fs_err::read_to_string(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conforms() {
        mal_testkit::check_files(&FsErrFiles);
    }

    #[test]
    fn errors_name_the_path() {
        let err = FsErrFiles.read_to_string("/no/such/file").unwrap_err();
        assert!(err.to_string().contains("/no/such/file"), "{err}");
    }
}
