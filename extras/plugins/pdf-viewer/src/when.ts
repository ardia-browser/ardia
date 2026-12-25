const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const MINUTE = 60_000;

function clock(date: Date): string {
  const hours = date.getHours();
  return `${hours % 12 || 12}:${String(date.getMinutes()).padStart(2, "0")} ${hours < 12 ? "AM" : "PM"}`;
}

export function whenLabel(stamp: string | null, now: number): string {
  const at = stamp ? Date.parse(stamp) : Number.NaN;
  if (!Number.isFinite(at)) return "";
  const age = now - at;
  if (age > -MINUTE && age < MINUTE) return "Just now";
  if (age >= 0 && age < 60 * MINUTE) return `${Math.floor(age / MINUTE)} min ago`;
  const date = new Date(at);
  const today = new Date(now);
  const day = `${MONTHS[date.getMonth()]} ${date.getDate()}`;
  if (date.getFullYear() !== today.getFullYear()) return `${day}, ${date.getFullYear()}`;
  return date.toDateString() === today.toDateString() ? `${clock(date)} Today` : `${clock(date)} ${day}`;
}
