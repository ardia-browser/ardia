export const MENU_ADDRESS_NATIVE_ID = "pageMenuAddress";

export const handsOffFromMenu = (platform: string, menuOpen: boolean) => platform === "ios" && menuOpen;
