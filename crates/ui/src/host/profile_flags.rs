#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProfileFlags {
    pub passwords_offered: bool,
    pub addresses_autofilled: bool,
    pub cards_autofilled: bool,
    pub page_loads: engine::PageLoads,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileFlagKind {
    PasswordsOffered,
    AddressesAutofilled,
    CardsAutofilled,
    PreloadPages,
    HttpsOnly,
}

impl ProfileFlags {
    pub fn set(&mut self, flag: ProfileFlagKind, on: bool) {
        let kept = match flag {
            ProfileFlagKind::PasswordsOffered => &mut self.passwords_offered,
            ProfileFlagKind::AddressesAutofilled => &mut self.addresses_autofilled,
            ProfileFlagKind::CardsAutofilled => &mut self.cards_autofilled,
            ProfileFlagKind::PreloadPages => &mut self.page_loads.preload_pages,
            ProfileFlagKind::HttpsOnly => &mut self.page_loads.https_only,
        };
        *kept = on;
    }
}
