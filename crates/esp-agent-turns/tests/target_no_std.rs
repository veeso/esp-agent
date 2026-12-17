//! Exercises `target!` without a standard prelude or a caller-side `alloc` import.

#![no_std]

#[test]
fn inserts_discovered_target_with_borrowed_aliases() {
    use esp_agent_entity_resolution::EntityCatalog;
    use esp_agent_turns::target;

    fn insert(catalog: &mut EntityCatalog<u32, ()>, id: u32, name: &str, aliases: &[&str]) {
        catalog
            .insert(target!(id, name, aliases = aliases.iter().copied()))
            .unwrap();
    }

    let mut catalog = EntityCatalog::new();
    insert(&mut catalog, 1, "desk lamp", &["desk one"]);
    assert_eq!(catalog.name(1), Some("desk lamp"));
    assert!(catalog.matches_target(1, "desk one"));
}

#[test]
fn static_and_local_catalogs_accept_const_expressions() {
    use esp_agent_entity_resolution::{TargetCatalog, TargetMatch};
    use esp_agent_turns::targets;

    #[derive(Debug, Clone, Copy)]
    enum Lamp {
        Desk(&'static u8),
        Kitchen,
    }

    impl PartialEq for Lamp {
        fn eq(&self, other: &Self) -> bool {
            match (self, other) {
                (Self::Desk(left), Self::Desk(right)) => core::ptr::eq(*left, *right),
                (Self::Kitchen, Self::Kitchen) => true,
                _ => false,
            }
        }
    }

    impl Eq for Lamp {}

    const fn kitchen() -> Lamp {
        Lamp::Kitchen
    }

    static CATALOG: TargetCatalog<Lamp> = targets! {
        device Desk = { static ID: u8 = 1; Lamp::Desk(&ID) }, "desk lamp" {}
        device Kitchen = kitchen(), "kitchen lamp" {}
        group ["both lamps"] = [Kitchen, Desk];
        choose "one lamp" from [Desk, Kitchen];
    };
    let catalog = targets! {
        device Desk = { static ID: u8 = 1; Lamp::Desk(&ID) }, "desk lamp" {}
        device Kitchen = kitchen(), "kitchen lamp" {}
        group ["both lamps"] = [Kitchen, Desk];
        choose "one lamp" from [Desk, Kitchen];
    };
    for catalog in [CATALOG, catalog] {
        let TargetMatch::Resolved(desk) = catalog.resolve_targets("desk lamp") else {
            panic!("desk lamp must resolve by name");
        };
        let [desk] = desk.as_slice() else {
            panic!("desk lamp must resolve to just one ID");
        };
        let TargetMatch::Resolved(group) = catalog.resolve_targets("both lamps") else {
            panic!("both lamps must resolve as a group");
        };
        assert_eq!(group.as_slice(), &[Lamp::Kitchen, *desk]);
        let TargetMatch::Ambiguous(choice) = catalog.resolve_targets("one lamp") else {
            panic!("one lamp must offer a choice");
        };
        assert_eq!(choice.as_slice(), &[*desk, Lamp::Kitchen]);
        assert_eq!(catalog.name(Lamp::Kitchen), Some("kitchen lamp"));
    }
}

#[test]
fn generated_catalog_names_do_not_shadow_the_caller() {
    use esp_agent_entity_resolution::TargetCatalog;
    use esp_agent_turns::targets;

    struct RawDevice;

    impl RawDevice {
        const ID: u8 = 7;
    }

    static CATALOG: TargetCatalog<u8> = targets! {
        device Desk = RawDevice::ID, "desk lamp" {}
    };
    let catalog = targets! {
        device Desk = RawDevice::ID, "desk lamp" {}
    };
    assert_eq!(CATALOG.name(7), Some("desk lamp"));
    assert_eq!(catalog.name(7), Some("desk lamp"));

    let catalog = targets! { device Hall = 8, "hall lamp" {} };
    assert_eq!(catalog.name(8_u16), Some("hall lamp"));
}
