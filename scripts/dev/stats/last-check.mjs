const CHANGES = [
  ["visitors", "visitors"],
  ["download clickers", "downloadClickers"],
  ["DMG downloads", "dmgDownloads"],
  ["update zips", "updateZips"],
  ["first launches", "firstLaunches"],
  ["stars", "stars"],
];

export const snapshot = ({ now, headline, copies, gitHub }) => ({
  at: now,
  visitors: headline?.allTime,
  downloadClickers: headline?.downloadsAll,
  dmgDownloads: gitHub?.dmg,
  updateZips: gitHub?.zips,
  firstLaunches: copies?.firstLaunches,
  stars: gitHub?.stars,
});

export const changesSince = (previous, current) =>
  CHANGES.filter(([, key]) => previous[key] != null && current[key] != null).map(([label, key]) => [label, current[key] - previous[key]]);
