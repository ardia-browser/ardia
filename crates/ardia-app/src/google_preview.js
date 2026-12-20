(async () => {
  const clean = value => (value || "").replace(/[\u202a-\u202e\u2066-\u2069]/g, "").replace(/\s+/g, " ").trim().slice(0, 180);
  const slot = location.pathname.match(/^\/(?:calendar|mail)\/u\/(\d+)(?:\/|$)/)?.[1];
  const account = slot ? `/u/${slot}` : "";
  const now = new Date();
  const today = now.toDateString();
  const shortDate = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short" });
  if (!slot && /^\/(?:mail|calendar)\/u\//.test(location.pathname)) {
    return { label: "Preview unavailable", rows: [], empty: "Open the inbox or calendar for this account" };
  }

  if (location.origin === "https://mail.google.com") {
    const base = `${location.origin}/mail${account}/`;
    const rows = [];
    const add = (subject, sender, id, badge) => rows.push({
      title: clean(sender) || "Unknown sender",
      detail: clean(subject) || "(No subject)",
      badge: clean(badge),
      url: /^[a-z0-9_-]{1,128}$/i.test(id || "") ? `${base}#inbox/${id}` : `${base}#inbox`,
    });
    const inbox = /^#(?:inbox(?:\/p\d+)?)?$/.test(location.hash || "#");
    if (inbox) {
      for (const row of document.querySelectorAll("tr.zA.zE")) {
        const sender = row.querySelector(".yW [email], [email]");
        const title = row.querySelector(".bog");
        if (!title) continue;
        add(title.textContent, sender?.getAttribute("name") || sender?.textContent || sender?.getAttribute("email"),
          row.querySelector("[data-legacy-thread-id]")?.getAttribute("data-legacy-thread-id"), row.querySelector(".xW")?.textContent);
        if (rows.length === 5) break;
      }
    }
    let empty = "No unread mail";
    if (!rows.length && !(inbox && document.querySelector("tr.zA"))) {
      try {
        const response = await fetch(base + "feed/atom", {
          mode: "same-origin", redirect: "error", signal: AbortSignal.timeout(1800),
        });
        if (!response.ok) throw new Error();
        const xml = await response.text();
        if (xml.length > 524288) throw new Error();
        const feed = new DOMParser().parseFromString(xml, "application/xml").documentElement;
        if (feed.localName !== "feed") throw new Error();
        for (const entry of feed.querySelectorAll("entry")) {
          const href = entry.querySelector("link")?.getAttribute("href");
          const received = new Date(entry.querySelector("modified")?.textContent || entry.querySelector("issued")?.textContent);
          const badge = received.toDateString() === today ? received.toLocaleTimeString(undefined, { timeStyle: "short" })
            : Number.isFinite(received.getTime()) ? shortDate.format(received) : "";
          add(entry.querySelector("title")?.textContent,
            entry.querySelector("author name")?.textContent || entry.querySelector("author email")?.textContent,
            new URL(href || "", base).searchParams.get("message_id"), badge);
          if (rows.length === 5) break;
        }
      } catch {
        empty = "Open your inbox to see unread mail";
      }
    }
    return { label: "Unread mail", rows, empty, cacheEmpty: empty === "No unread mail" };
  }

  if (location.origin !== "https://calendar.google.com") return null;
  const tomorrow = new Date(now);
  tomorrow.setDate(now.getDate() + 1);
  const events = new Map();
  const months = "jan feb mar apr may jun jul aug sep oct nov dec".split(" ");
  const datePattern = /\b(?:\d{4}-\d\d-\d\d|(?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)[a-z]* \d{1,2},? \d{4}|(\d{1,2})\.? (\p{L}{3})\p{L}*\.? (\d{4}))\b/iu;
  const clock = /^(?:kl\.? )?(\d{1,2})(?:[:.](\d\d))?\s*(am|pm)?(?:\s*(?:to|til|[-–—])\s*(\d{1,2})(?:[:.](\d\d))?\s*(am|pm)?)?$/i;
  const minute = (hour, minutes, period) => 60 * (period ? Number(hour) % 12 + (period.toLowerCase() === "pm" ? 12 : 0) : Number(hour)) + Number(minutes || 0);
  const dayFor = (chip, spokenDate) => {
    const iso = chip.closest("[data-date]")?.getAttribute("data-date") || spokenDate?.[0];
    if (spokenDate?.[1] && iso === spokenDate[0]) {
      const month = spokenDate[2].toLowerCase().replace("mai", "may").replace("okt", "oct").replace("des", "dec");
      const index = months.indexOf(month);
      if (index >= 0) return new Date(+spokenDate[3], index, +spokenDate[1]);
    }
    if (iso) {
      const day = new Date(/^\d{4}-\d\d-\d\d$/.test(iso) ? iso + "T00:00:00" : iso);
      if (Number.isFinite(day.getTime())) return day;
    }
    const key = Number(chip.closest("[data-datekey]")?.getAttribute("data-datekey"));
    if (key > 0 && key < 65536) return new Date(1970 + (key >> 9), ((key >> 5) & 15) - 1, key & 31);
    return null;
  };
  for (const chip of document.querySelectorAll("[data-eventid]")) {
    const id = chip.getAttribute("data-eventid");
    if (!id || events.has(id) || chip.closest('[aria-hidden="true"], [hidden]')) continue;
    const text = clean(chip.getAttribute("aria-label") || chip.querySelector(".ynRLnc, .XuJrye")?.textContent ||
      Array.from(chip.querySelectorAll("div, span")).find(el => !el.childElementCount && el.textContent.includes(", "))?.textContent || chip.textContent);
    if (!text) continue;
    const day = dayFor(chip, datePattern.exec(text));
    const parts = text.replace(datePattern, "").split(",").map(part => part.trim()).filter(Boolean);
    if (day && /^(Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday|mandag|tirsdag|onsdag|torsdag|fredag|lørdag|søndag)$/i.test(parts[0])) parts.shift();
    const time = parts[0]?.match(clock);
    const hasTime = time || /^(all day|hele dagen)$/i.test(parts[0]);
    const title = parts[hasTime ? 1 : 0];
    if (!title) continue;
    const period = time?.[3] || (time?.[6] && Number(time[1]) % 12 <= Number(time[4]) % 12 ? time[6] : "");
    const start = time ? minute(time[1], time[2], period) : 0;
    let end = time?.[4] ? minute(time[4], time[5], time[6]) : 1440;
    if (end <= start) end += 1440;
    if (day && new Date(day).setMinutes(end) <= now.getTime()) continue;
    const starts = day ? new Date(day).setMinutes(start) : Infinity;
    const ongoing = time?.[4] && starts <= now.getTime();
    const badge = !day ? "" : ongoing ? "Now" : day.toDateString() === today ? "Today"
      : day.toDateString() === tomorrow.toDateString() ? "Tomorrow" : shortDate.format(day);
    events.set(id, {
      sort: starts,
      row: {
        title,
        detail: hasTime ? parts[0] : "",
        badge,
        url: /^[\w=-]{1,512}$/.test(id) ? `${location.origin}/calendar${account}/r/eventedit/${id}` : "",
      },
    });
  }
  const sorted = Array.from(events.values()).sort((a, b) => a.sort - b.sort).slice(0, 5);
  const empty = document.querySelector("main, [role=main], [role=grid]") ? "No upcoming events in this view" : "Open Google Calendar to load your schedule";
  return { label: "Upcoming events", rows: sorted.map(event => event.row), empty };
})
