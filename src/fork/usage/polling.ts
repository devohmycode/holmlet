import type { UsageId, UsageProvider } from "../../platform/services";

export const CLAUDE_INTERVALS = [30, 60, 120, 300, 600] as const;
export type ClaudeInterval = typeof CLAUDE_INTERVALS[number];

export function claudeInterval(value: unknown): ClaudeInterval {
  return CLAUDE_INTERVALS.find((seconds) => seconds === value) ?? 60;
}

export interface UsageState {
  providers: UsageProvider[];
  loading: boolean;
  updatedAt: number | null;
}

type Fetch = (ids: UsageId[], seconds: ClaudeInterval) => Promise<UsageProvider[]>;
type Group = "claude" | "visible";
type Job = { timer?: ReturnType<typeof setTimeout>; pending?: Promise<void>; due: number };

const minute = 60_000;

// Rust serializes requests and enforces the cache deadline even on a manual refresh.
export function nextClaudePoll(p: UsageProvider | undefined, now: number, seconds: ClaudeInterval) {
  if (p?.retryAt && p.retryAt > now) return p.retryAt;
  return p && !p.error && p.updatedAt + seconds * 1000 > now ? p.updatedAt + seconds * 1000 : now + seconds * 1000;
}

/** One owner in the main window. Neither a slow visible provider nor hiding the panel stops Claude. */
export function createQuotaPoller(fetch: Fetch, publish: (state: UsageState) => void) {
  let ids: UsageId[] = [];
  let visible = false;
  let interval: ClaudeInterval = 60;
  let updatedAt: number | null = null;
  const readings = new Map<UsageId, UsageProvider>();
  const jobs: Record<Group, Job> = { claude: { due: 0 }, visible: { due: 0 } };

  const members = (group: Group) => ids.filter((id) => (id === "claude") === (group === "claude"));
  const emit = () => publish({
    providers: ids.flatMap((id) => readings.get(id) ?? []),
    loading: !!(jobs.claude.pending || jobs.visible.pending),
    updatedAt,
  });

  function schedule(group: Group) {
    const job = jobs[group];
    clearTimeout(job.timer);
    if (job.pending || !members(group).length || (group === "visible" && !visible)) return;
    const wait = job.due - Date.now();
    if (wait <= 0) void run(group);
    else job.timer = setTimeout(() => schedule(group), Math.min(wait, 2_147_483_647));
  }

  function run(group: Group): Promise<void> {
    const job = jobs[group];
    if (job.pending) return job.pending;
    const selected = members(group);
    if (!selected.length) return Promise.resolve();
    clearTimeout(job.timer);
    job.pending = fetch(selected, interval).then((providers) => {
      // Changing providers or the Claude interval replaces the job and invalidates late replies.
      if (jobs[group] !== job) return;
      for (const p of providers) if (selected.includes(p.id)) readings.set(p.id, p);
      updatedAt = Date.now();
      job.due = group === "claude" ? nextClaudePoll(providers[0], updatedAt, interval) : updatedAt + minute;
    }).catch(() => {
      // An IPC failure must not discard the last reading or create a tight retry loop.
      job.due = Date.now() + (group === "claude" ? interval * 1000 : minute);
    }).finally(() => {
      if (jobs[group] !== job) return;
      job.pending = undefined;
      emit();
      schedule(group);
    });
    emit();
    return job.pending;
  }

  function configure(next: UsageId[], shown: boolean, seconds: ClaudeInterval) {
    if (ids.join() === next.join() && visible === shown && interval === seconds) return;
    const previous = ids;
    const changedInterval = interval !== seconds;
    ids = next;
    visible = shown;
    interval = seconds;
    for (const id of previous) if (!ids.includes(id)) readings.delete(id);
    if (!ids.length) updatedAt = null;
    for (const group of ["claude", "visible"] as const) {
      const current = members(group);
      if ((group === "claude" && changedInterval) || current.some((id) => !previous.includes(id)) ||
          previous.some((id) => (id === "claude") === (group === "claude") && !current.includes(id))) {
        clearTimeout(jobs[group].timer);
        jobs[group] = { due: 0 };
      }
      schedule(group);
    }
    emit();
  }

  async function refresh() {
    await Promise.all([run("claude"), run("visible")]);
  }

  return { configure, refresh };
}
