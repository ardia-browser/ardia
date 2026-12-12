const HOST: &str = "go";

pub(super) fn is_go_link(name: &str, path: &str) -> bool {
    name == HOST
        && path
            .strip_prefix('/')
            .is_some_and(|slug| !slug.is_empty() && !slug.starts_with('/'))
}
