# YouTube filter audit

Source of truth: the pinned uBOL Safari bundle `2026.1204.2038` in `ubol-webkit.sh`, SHA-256 `beace191db109d5b82d9c18e2c660a209b84c7383599cf6dfd961133716defca`.

## Coverage present in the pinned bundle

The checked-in fixture records upstream network rules by ruleset and rule ID. uBlock filters block third-party media URLs containing `_ad_` on YouTube and the YouTube `youtubei/v1/log_event` endpoint. EasyList blocks `/pagead/` and `youtubei/v1/player/ad_break`, and allows the `get_video_info` request used by YouTube Music and YouTube TV. EasyPrivacy blocks YouTube ad statistics and `get_video` tracking requests.

EasyList's YouTube cosmetic selectors hide ad slots and merch shelves on watch pages. The fixture tests their host scope and selector content. Procedural selectors such as uBlock's text-matching `Ad` rule are indexed for Ardia's cosmetic script path, not emitted as native CSS rules.

## Conversion limits

uBlock filters rule 6736 removes a query parameter from YouTube iframe and XHR URLs. The WebKit converter skips it as `redirect-not-expressible`, because native rules cannot rewrite query strings. EasyList rule 106 redirects certain Googlevideo media to a no-op MP4. The converter keeps its existing safe behavior, dropping the media type before converting that redirect to a block.

WebKit rules also cannot express request method, response header, top-domain, or tab-ID conditions, nor unsupported URL or regular-expression patterns. Unsupported actions and condition cases now appear as reason counts in each generated `rulesets.json` entry's `skippedReasons` field.

No YouTube page script, player response rewrite, or request rewrite is part of this change. The local native harness checks that an ad resource is blocked, the player and video stand-ins remain reachable, and the ad slot selector is hidden.
