use std::fs::DirEntry;
use std::io;

pub fn sorted_names(
    entries: impl IntoIterator<Item = io::Result<DirEntry>>,
) -> io::Result<Vec<String>> {
    let mut names = entries
        .into_iter()
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect::<io::Result<Vec<_>>>()?;
    names.sort();
    Ok(names)
}

pub fn optional_names(
    opened: io::Result<impl IntoIterator<Item = io::Result<DirEntry>>>,
) -> io::Result<Vec<String>> {
    match opened {
        Ok(entries) => sorted_names(entries),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listing_that_breaks_off_is_an_error_and_never_a_short_list() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["b", "a"] {
            std::fs::write(dir.path().join(name), name).unwrap();
        }
        let whole = || std::fs::read_dir(dir.path()).unwrap();
        assert_eq!(sorted_names(whole()).unwrap(), ["a", "b"]);
        for kind in [
            io::ErrorKind::NotFound,
            io::ErrorKind::PermissionDenied,
            io::ErrorKind::Other,
        ] {
            let opening = optional_names(Err::<std::fs::ReadDir, _>(io::Error::from(kind)));
            if kind == io::ErrorKind::NotFound {
                assert!(opening.unwrap().is_empty());
            } else {
                assert_eq!(opening.unwrap_err().kind(), kind);
            }
            for count in 0..=2 {
                for at in 0..=count {
                    let entries = || {
                        let mut entries = whole().take(count);
                        let before: Vec<_> = entries.by_ref().take(at).collect();
                        before
                            .into_iter()
                            .chain([Err(io::Error::from(kind))])
                            .chain(entries)
                    };
                    assert_eq!(sorted_names(entries()).unwrap_err().kind(), kind);
                    assert_eq!(optional_names(Ok(entries())).unwrap_err().kind(), kind);
                }
            }
        }
    }
}
