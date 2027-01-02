pub(super) const SHELLS: &[&str] = &[
    "sh",
    "ash",
    "bash",
    "dash",
    "zsh",
    "ksh",
    "mksh",
    "fish",
    "tcsh",
    "csh",
    "busybox",
    "toybox",
    "coreutils",
    "env",
];

pub(super) const INTERPRETERS: &[&str] = &[
    "python",
    "pypy",
    "node",
    "nodejs",
    "bun",
    "deno",
    "perl",
    "ruby",
    "jruby",
    "php",
    "php-cgi",
    "php-fpm",
    "lua",
    "luajit",
    "tclsh",
    "wish",
    "expect",
    "java",
    "mono",
    "dotnet",
    "pwsh",
    "rscript",
    "julia",
    "qjs",
    "gjs",
    "guile",
    "racket",
    "escript",
    "erl",
    "elixir",
    "osascript",
    "swift",
    "swift-frontend",
];

pub(super) const CODE_HOSTS: &[&str] = &[
    "valgrind",
    "gdb",
    "gdb-multiarch",
    "lldb",
    "electron",
    "box64",
    "box86",
    "fex",
    "fexinterpreter",
    "fexloader",
    "fexbash",
    "rosetta",
    "wine",
    "wine-preloader",
    "wine64-preloader",
];

pub(super) const RELAYS: &[&str] = &[
    "socat",
    "nc",
    "ncat",
    "netcat",
    "websocat",
    "curl",
    "ssh",
    "sshd",
    "sshd-session",
    "sshd-auth",
    "dropbear",
    "dbclient",
    "systemd-socket-proxyd",
];

pub(super) const WINDOWS_HOSTS: &[&str] = &[
    "cmd",
    "powershell",
    "powershell_ise",
    "wsl",
    "conhost",
    "openconsole",
    "py",
    "pyw",
    "py_d",
    "pyw_d",
    "python_d",
    "pythonw",
    "pythonw_d",
    "javaw",
    "wscript",
    "cscript",
    "mshta",
    "php-win",
    "rubyw",
    "wperl",
    "rundll32",
    "regsvr32",
    "dllhost",
    "msbuild",
    "installutil",
    "regasm",
    "regsvcs",
    "cdb",
    "ntsd",
    "windbg",
    "plink",
];

pub(super) const WINDOWS_HOST_PREFIX: &str = "autohotkey";

pub(super) const LOADER_AND_EMULATOR_PREFIXES: &[&str] = &["ld-", "ld.so", "qemu-"];

const ABI_LETTERS: &[char] = &['t', 'd', 'm', 'u'];

pub(super) fn is_version_suffix(rest: &str) -> bool {
    let rest = rest.strip_suffix("-dbg").unwrap_or(rest);
    if rest.is_empty() {
        return true;
    }
    let numbered = rest.strip_prefix(['-', '_']).unwrap_or(rest);
    let unsuffixed = numbered.trim_end_matches(ABI_LETTERS);
    numbered.len() - unsuffixed.len() <= 2
        && unsuffixed.starts_with(|c: char| c.is_ascii_digit())
        && unsuffixed.ends_with(|c: char| c.is_ascii_digit())
        && unsuffixed
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | '_'))
}
