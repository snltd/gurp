use crate::types::ApplySummary;
use camino::Utf8PathBuf;
use std::sync::LazyLock;
use std::time::Duration;

//--- Filesystem locations
pub const GURP_DIR: &str = "/var/gurp";
pub const GURP_DIR_CACHE: &str = "/var/gurp/cache";
#[cfg(test)]
pub const GURP_DIR_TMP: &str = "/tmp";
#[cfg(not(test))]
pub const GURP_DIR_TMP: &str = "/var/gurp/tmp";
pub const GURP_DIR_REPORT: &str = "/var/gurp/report";
pub const GURP_DIR_CONSOLE_LOG: &str = "/var/gurp/console_log";
pub const GURP_DIR_STATIC_FACTS: &str = "/var/gurp/facts";
pub const GURP_LOCKFILE: &str = "/var/run/gurp.lock";
pub const MANIFEST_DIR: &str = "/opt/site/lib/smf/manifest";
pub const GEM_BIN_DIR: &str = "/opt/ooce/bin";

//--- Sandbox configuration
// Sandboxing disables certain features from the embedded Janet interpreter. Once the
// sandbox function is called, it cannot be called again.
//
// Capabilities in this list are forbidden. Don't forget the :, cos they're Janet keywords.
// For even a basic config to compile :compile, :fs, :fs-read, and :unmarshall must be enabled.
// The capabilities list has changed in the past.
// (doc sandbox) in the REPL lists capabilities.
pub const SANDBOX_FORBIDDEN_CAPABILITIES: &[&str] = &[
    ":asm",
    ":chroot",
    ":ffi",
    ":ffi-define",
    ":ffi-jit",
    ":ffi-use",
    ":fs-temp",
    ":fs-write",
    ":hrtime",
    ":modules",
    ":net",
    ":net-connect",
    ":net-listen",
    ":sandbox",
    ":signal",
    ":subprocess",
    ":threads",
];

// --- Compile-time command execution
// RUN_SAFE_CMDS can be executed through run-safe-cmd. Only commands which exactly match
// will be executed. This is used for facts.
pub const RUN_SAFE_CMDS: &[&str] = &[
    "/bin/uname -X",
    "/bin/uname -n",
    "/bin/zonename",
    "/usr/sbin/dladm show-link",
    "/usr/sbin/dladm show-phys",
    "/usr/sbin/ipadm show-addr",
    "/usr/sbin/ipadm show-if",
    "/usr/sbin/mount",
    "/usr/sbin/zfs list -p",
    "/usr/sbin/zoneadm list -cv",
    "/usr/sbin/zpool list -p",
];

// RUN_CMDS can be called though run-cmd. If the command matches, that's good enough: it will
// be run with whatever arguments the user gave. Think carefully!
pub const RUN_CMDS: &[&str] = &["/bin/ls"];

//--- Protected Resources
// Anything PROTECTED cannot be removed. But it can be changed.
pub static PROTECTED_DIRS: LazyLock<Vec<Utf8PathBuf>> = LazyLock::new(|| {
    vec![
        Utf8PathBuf::from("/"),
        Utf8PathBuf::from("/bin"),
        Utf8PathBuf::from("/etc"),
        Utf8PathBuf::from("/lib"),
        Utf8PathBuf::from("/sbin"),
        Utf8PathBuf::from("/usr"),
        Utf8PathBuf::from("/usr/lib"),
    ]
});

pub static PROTECTED_FILES: LazyLock<Vec<Utf8PathBuf>> = LazyLock::new(|| {
    vec![
        Utf8PathBuf::from("/bin/ps"),
        Utf8PathBuf::from("/etc/shadow"),
        Utf8PathBuf::from("/etc/passwd"),
        Utf8PathBuf::from("/etc/group"),
    ]
});

pub static PROTECTED_USERS: &[&str] = &[
    "root", "daemon", "bin", "sys", "adm", "lp", "uucp", "nuucp", "dladm", "netadm", "netcfg",
    "listen", "gdm", "unknown", "nobody", "noaccess", "nobody4", "pkg5srv",
];

pub static PROTECTED_GROUPS: &[&str] = &["root", "other", "bin", "sys", "adm", "tty", "daemon"];

//--- Client/server things
pub const CLIENT_RETRIES: u64 = 5;
pub const CLIENT_API_VERSION: &str = "v1";
pub const SERVER_PORT: u16 = 1867;
pub const SERVER_METRICS_INTERVAL: Duration = Duration::from_secs(10);

//--- Service-related things
pub const IPF_SVC: &str = "svc:/network/ipfilter:default";
pub const SVC_WAIT_INTERVAL: Duration = Duration::from_secs(1);
pub const SVC_WAIT_TIMEOUT: Duration = Duration::from_secs(20);

//--- Miscellany
pub const DEFAULT_TERM_WIDTH: usize = 80;
pub const UREQ_BUFFER_SIZE: u64 = 104_857_600; // 100Mb

//--- It is unlikely you would change anything south of here.
pub const GURP_VERSION: &str = env!("CARGO_PKG_VERSION");

// Binaries gurp is allowed to run
pub const APK_BIN: &str = "/sbin/apk";
pub const CRONTAB_BIN: &str = "/bin/crontab";
pub const DISPADMIN_BIN: &str = "/usr/sbin/dispadmin";
pub const DLADM_BIN: &str = "/usr/sbin/dladm";
pub const FLOWADM_BIN: &str = "/usr/sbin/flowadm";
pub const GEM_BIN: &str = "/opt/ooce/bin/gem";
pub const GROUPADD_BIN: &str = "/usr/sbin/groupadd";
pub const GROUPDEL_BIN: &str = "/usr/sbin/groupdel";
pub const GROUPMOD_BIN: &str = "/usr/sbin/groupmod";
pub const GROUPS_BIN: &str = "/bin/groups";
pub const IPADM_BIN: &str = "/usr/sbin/ipadm";
pub const IPMPSTAT_BIN: &str = "/usr/sbin/ipmpstat";
pub const IPF_BIN: &str = "/usr/sbin/ipf";
pub const IPFSTAT_BIN: &str = "/usr/sbin/ipfstat";
pub const IPNAT_BIN: &str = "/usr/sbin/ipnat";
pub const MKISOFS_BIN: &str = "/bin/mkisofs";
pub const NETSTAT_BIN: &str = "/bin/netstat";
pub const OPENSSL_BIN: &str = "/bin/openssl";
pub const PKG_BIN: &str = "/bin/pkg";
pub const PKGIN_BIN: &str = "/opt/local/bin/pkgin";
pub const PROFILES_BIN: &str = "/bin/profiles";
pub const PS_BIN: &str = "/bin/ps";
pub const QEMU_IMG_BIN: &str = "/opt/ooce/bin/qemu-img";
pub const ROUTE_BIN: &str = "/usr/sbin/route";
pub const SHARECTL_BIN: &str = "/usr/sbin/sharectl";
pub const SMBADM_BIN: &str = "/usr/sbin/smbadm";
pub const SVCADM_BIN: &str = "/usr/sbin/svcadm";
pub const SVCCFG_BIN: &str = "/usr/sbin/svccfg";
pub const SVCPROP_BIN: &str = "/usr/bin/svcprop";
pub const SVCS_BIN: &str = "/bin/svcs";
pub const USERADD_BIN: &str = "/usr/sbin/useradd";
pub const USERDEL_BIN: &str = "/usr/sbin/userdel";
pub const USERMOD_BIN: &str = "/usr/sbin/usermod";
pub const ZFS_BIN: &str = "/usr/sbin/zfs";
pub const ZFS_LX_BIN: &str = "/native/usr/sbin/zfs";
pub const ZLOGIN_BIN: &str = "/usr/sbin/zlogin";
pub const ZONEADM_BIN: &str = "/usr/sbin/zoneadm";
pub const ZONECFG_BIN: &str = "/usr/sbin/zonecfg";
pub const ZSTD_BIN: &str = "/bin/zstd";

// Linux and MacOS for CI and dev: needed by the archive tests
#[cfg(target_os = "linux")]
pub const GTAR_BIN: &str = "/usr/bin/tar";
#[cfg(target_os = "macos")]
pub const GTAR_BIN: &str = "/opt/homebrew/bin/gtar";
#[cfg(target_os = "illumos")]
pub const GTAR_BIN: &str = "/usr/bin/gtar";

// Shorthands for resources changes
pub const ONE_RESOURCE_ONE_CHANGE: ApplySummary = ApplySummary {
    resources: 1,
    changes: 1,
};

pub const ONE_RESOURCE_NO_CHANGE: ApplySummary = ApplySummary {
    resources: 1,
    changes: 0,
};

pub const NO_RESOURCES_TO_CHANGE: ApplySummary = ApplySummary {
    resources: 0,
    changes: 0,
};
