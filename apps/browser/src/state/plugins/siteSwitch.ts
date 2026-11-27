export const SITES_TRANSPORT_ENABLED = false;

export const SITES_TRANSPORT_OFF_REASON =
  "Ardia's site sign-in is off in this version: it turns back on once the engine refuses a redirect to another site before following it.";

export const SITES_TRANSPORT_OFF_NOTE = "Not in use in this version of Ardia: site sign-in for plugins is off until Ardia can stop a site from sending it to another one.";

let enabledForTests = false;

export const sitesTransportOn = () => SITES_TRANSPORT_ENABLED || enabledForTests;

export const enableSitesTransportForTests = (on: boolean) => void (enabledForTests = on);
