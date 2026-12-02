// Number formats that match Activity Monitor.

const KB = 1024;
const UNITS = ["bytes", "KB", "MB", "GB", "TB"];

/** "1.23 GB", "456.7 MB", "12 KB", "512 bytes" (binary units, like Activity Monitor). */
export function bytes(n: number | null | undefined): string {
  if (n == null || !Number.isFinite(n)) return "–";
  if (n < KB) return `${Math.round(n)} bytes`;
  let v = n;
  let i = 0;
  while (v >= KB && i < UNITS.length - 1) {
    v /= KB;
    i++;
  }
  const digits = v >= 100 ? 1 : 2;
  return `${v.toFixed(i === 1 ? (v >= 100 ? 0 : 1) : digits)} ${UNITS[i]}`;
}

export function rate(n: number | null | undefined): string {
  if (n == null) return "–";
  return `${bytes(n)}/s`;
}

export function percent(n: number | null | undefined, digits = 1): string {
  if (n == null || !Number.isFinite(n)) return "–";
  return n.toFixed(digits);
}

/** CPU time like Activity Monitor: "4.21", "1:02.33", "3:04:05.67". */
export function cpuTime(seconds: number | null | undefined): string {
  if (seconds == null) return "–";
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const s = seconds % 60;
  const ss = s.toFixed(2).padStart(5, "0");
  if (h > 0) return `${h}:${String(m).padStart(2, "0")}:${ss}`;
  if (m > 0) return `${m}:${ss}`;
  return s.toFixed(2);
}

const intFmt = new Intl.NumberFormat("en-US");

export function count(n: number | null | undefined): string {
  if (n == null) return "–";
  return intFmt.format(Math.round(n));
}

/** "3:25" (hours:minutes) for battery estimates. */
export function hoursMinutes(minutes: number | null | undefined): string {
  if (minutes == null || minutes <= 0) return "Calculating…";
  const h = Math.floor(minutes / 60);
  const m = Math.round(minutes % 60);
  return `${h}:${String(m).padStart(2, "0")}`;
}

/** "2 days, 3:04" uptime. */
export function uptime(seconds: number): string {
  const d = Math.floor(seconds / 86400);
  const h = Math.floor((seconds % 86400) / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const hm = `${h}:${String(m).padStart(2, "0")}`;
  if (d === 0) return hm;
  return `${d} ${d === 1 ? "day" : "days"}, ${hm}`;
}

const timeFmt = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });
const dayTimeFmt = new Intl.DateTimeFormat(undefined, { weekday: "short", hour: "numeric", minute: "2-digit" });

/** Wall-clock time; adds the weekday when it isn't today. */
export function clock(at: number, now = Date.now() / 1000): string {
  const d = new Date(at * 1000);
  const n = new Date(now * 1000);
  return d.toDateString() === n.toDateString() ? timeFmt.format(d) : dayTimeFmt.format(d);
}

/** "just now", "5 min ago", "2 hr ago", then the clock time (after a day, the date). */
export function ago(at: number, now = Date.now() / 1000): string {
  const s = now - at;
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} hr ago`;
  return clock(at, now);
}

export function celsius(c: number | null | undefined): string {
  return c == null ? "–" : `${c.toFixed(0)}°C`;
}

export function watts(w: number | null | undefined): string {
  if (w == null) return "–";
  return w >= 10 ? `${w.toFixed(1)} W` : `${w.toFixed(2)} W`;
}

/** Short sizes for tight places: "13.6 GB", "478 MB", "96 KB". */
export function short(n: number | null | undefined): string {
  if (n == null || !Number.isFinite(n)) return "–";
  if (n < KB) return `${Math.round(n)} B`;
  let v = n;
  let i = 0;
  while (v >= KB && i < UNITS.length - 1) {
    v /= KB;
    i++;
  }
  return `${i >= 3 && v < 100 ? v.toFixed(1) : Math.round(v)} ${UNITS[i]}`;
}
