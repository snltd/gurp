use crate::file::NameOrId;
use anyhow::Context;
use nix::unistd::{Gid, Group, Uid, User};

pub fn owner_from(owner: &NameOrId) -> anyhow::Result<Uid> {
    Ok(match owner {
        NameOrId::Id(val) => Uid::from_raw(*val),
        NameOrId::Name(val) => {
            User::from_name(val)?
                .with_context(|| format!("No such user: {val}"))?
                .uid
        }
    })
}

pub fn group_from(group: &NameOrId) -> anyhow::Result<Gid> {
    Ok(match group {
        NameOrId::Id(val) => Gid::from_raw(*val),
        NameOrId::Name(val) => {
            Group::from_name(val)?
                .with_context(|| format!("No such group: {val}"))?
                .gid
        }
    })
}

#[cfg(test)]
mod test {
    use super::*;

    fn name(s: &str) -> NameOrId {
        NameOrId::Name(s.to_string())
    }

    // --- owner_from ---

    #[test]
    fn owner_from_id_passes_through() {
        // No lookup happens for numeric IDs, so this works even for IDs
        // that don't exist on the system.
        let uid = owner_from(&NameOrId::Id(4_000_000)).unwrap();
        assert_eq!(uid, Uid::from_raw(4_000_000));
    }

    #[test]
    fn owner_from_zero_id() {
        assert_eq!(owner_from(&NameOrId::Id(0)).unwrap(), Uid::from_raw(0));
    }

    #[test]
    fn owner_from_name_resolves_root() {
        let uid = owner_from(&name("root")).unwrap();
        assert_eq!(uid, Uid::from_raw(0));
    }

    #[test]
    fn owner_from_unknown_name_errors_with_context() {
        let err = owner_from(&name("no-such-user-xyzzy")).unwrap_err();
        assert_eq!(err.to_string(), "No such user: no-such-user-xyzzy");
    }

    #[test]
    fn owner_from_current_user_by_name_matches_uid() {
        // Round-trip: look up the current user's name, resolve it back.
        let me = User::from_uid(Uid::current())
            .unwrap()
            .expect("current user exists");
        let uid = owner_from(&name(&me.name)).unwrap();
        assert_eq!(uid, Uid::current());
    }

    // --- group_from ---

    #[test]
    fn group_from_id_passes_through() {
        let gid = group_from(&NameOrId::Id(4_000_000)).unwrap();
        assert_eq!(gid, Gid::from_raw(4_000_000));
    }

    #[test]
    fn group_from_zero_id() {
        assert_eq!(group_from(&NameOrId::Id(0)).unwrap(), Gid::from_raw(0));
    }

    #[test]
    fn group_from_name_resolves_gid_zero_group() {
        // Group 0 is "root" on Linux and "wheel" on macOS/BSD, so look up
        // its name rather than hard-coding it.
        let g = Group::from_gid(Gid::from_raw(0))
            .unwrap()
            .expect("gid 0 exists");
        let gid = group_from(&name(&g.name)).unwrap();
        assert_eq!(gid, Gid::from_raw(0));
    }

    #[test]
    fn group_from_unknown_name_errors_with_context() {
        let err = group_from(&name("no-such-group")).unwrap_err();
        assert_eq!(err.to_string(), "No such group: no-such-group");
    }

    #[test]
    fn group_from_current_group_by_name_matches_gid() {
        let g = Group::from_gid(Gid::current())
            .unwrap()
            .expect("current group exists");
        let gid = group_from(&name(&g.name)).unwrap();
        assert_eq!(gid, Gid::current());
    }
}
