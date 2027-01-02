# Saving the Cargo cache

`--zstd=ldmHashRateLog=12` looks like a stray tuning flag, but it keeps `--long=27` (#20762) from holding the save to one core (#21233). Judge a compression change by what one save and its own restores cost together: save time + restores per save × (download + decode). `main` saves most caches about once for every four restores, so never add up the restores of different caches.
