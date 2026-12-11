use super::*;
use crate::tab_lifecycle::tests::World;

fn spec_muted(world: &World, tab: &TabId) -> bool {
    let state = world.app.store().snapshot();
    world
        .app
        .webkit_spec(&state, tab)
        .expect("a page spec")
        .muted
}

#[test]
fn a_webkit_page_opens_muted_when_its_tab_or_its_site_is_muted() {
    let world = World::new(2);
    let (site_tab, own_tab) = (world.hidden[0].clone(), world.hidden[1].clone());
    assert!(!spec_muted(&world, &site_tab));
    world
        .app
        .dispatch_action(Action::SetSiteMuted {
            tab: site_tab.clone(),
            muted: true,
        })
        .expect("the site mutes");
    world
        .app
        .dispatch_action(Action::SetMuted {
            tab: own_tab.clone(),
            muted: true,
        })
        .expect("the tab mutes");
    assert!(spec_muted(&world, &site_tab));
    assert!(spec_muted(&world, &own_tab));
    assert!(!spec_muted(&world, &world.front));
}
