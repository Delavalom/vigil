// Mirrors the Rust structs (serde camelCase).

export interface ProcessRow {
  pid: number;
  ppid: number;
  uid: number;
  user: string;
  name: string;
  path: string | null;
  kind: string;
  sandboxed: boolean | null;
  full: boolean;
  started: number | null;
  cpuPct: number | null;
  cpuTimeS: number | null;
  threads: number | null;
  idleWakeups: number | null;
  memory: number | null;
  realMemory: number | null;
  peakMemory: number | null;
  /** Bytes of this process's memory held compressed. */
  compressed: number | null;
  /** Mach ports the process holds; needs the helper for most processes. */
  ports: number | null;
  energyImpact: number | null;
  powerW: number | null;
  preventingSleep: boolean;
  /** True while macOS has the app napping (App Nap). */
  appNap: boolean | null;
  diskRead: number | null;
  diskWritten: number | null;
  diskReadRate: number | null;
  diskWriteRate: number | null;
  netRx: number | null;
  netTx: number | null;
  netRxPackets: number | null;
  netTxPackets: number | null;
  netRxRate: number | null;
  netTxRate: number | null;
  gpuPct: number | null;
  gpuTimeS: number | null;
}

export interface Battery {
  percent: number;
  charging: boolean;
  onBattery: boolean;
  timeToEmptyMin: number | null;
  timeToFullMin: number | null;
}

export interface SystemSnapshot {
  at: number;
  intervalS: number;
  cpuUser: number;
  cpuSystem: number;
  cpuIdle: number;
  cores: number[];
  perfCores: number;
  efficiencyCores: number;
  loadAvg: [number, number, number];
  processes: number;
  threads: number;
  uptimeS: number;
  memTotal: number;
  memUsed: number;
  memApp: number;
  memWired: number;
  memCompressed: number;
  memCached: number;
  swapUsed: number;
  swapTotal: number;
  pressureLevel: number;
  pressurePct: number;
  diskReadBytes: number;
  diskWriteBytes: number;
  diskReadOps: number;
  diskWriteOps: number;
  diskReadRate: number;
  diskWriteRate: number;
  diskReadOpsRate: number;
  diskWriteOpsRate: number;
  diskFree: number;
  diskTotal: number;
  netRxBytes: number;
  netTxBytes: number;
  netRxPackets: number;
  netTxPackets: number;
  netRxRate: number;
  netTxRate: number;
  netRxPacketsRate: number;
  netTxPacketsRate: number;
  energyImpactTotal: number;
  battery: Battery | null;
}

export interface Temp {
  name: string;
  celsius: number;
}

export interface Fan {
  id: number;
  rpm: number;
  minRpm: number;
  maxRpm: number;
}

export interface SensorSample {
  cpuPowerW: number | null;
  gpuPowerW: number | null;
  anePowerW: number | null;
  dramPowerW: number | null;
  systemPowerW: number | null;
  gpuActivePct: number | null;
  gpuFreqMhz: number | null;
  cpuTempC: number | null;
  gpuTempC: number | null;
  temps: Temp[];
  fans: Fan[];
}

export interface Live {
  at: number;
  system: SystemSnapshot;
  sensors: SensorSample;
  rows: ProcessRow[];
  windowed: number[];
  power12h: Record<string, number>;
  recentApps: string[];
  helperConnected: boolean;
  helperOutdated: boolean;
  netBackend: string;
  hidden: number;
  unreadAlerts: number;
  myUid: number;
  myPid: number;
}

export interface Tick {
  at: number;
  cpuUser: number;
  cpuSystem: number;
  pressurePct: number;
  pressureLevel: number;
  energy: number;
  diskRead: number;
  diskWrite: number;
  diskReadOps: number;
  diskWriteOps: number;
  netRx: number;
  netTx: number;
  netRxPackets: number;
  netTxPackets: number;
  gpu: number | null;
  cpuPower: number | null;
  gpuPower: number | null;
  cpuTemp: number | null;
}

export interface SystemPoint {
  at: number;
  cpu: number;
  memUsed: number;
  memTotal: number;
  swapUsed: number;
  pressureLevel: number;
  pressurePct: number;
  diskReadRate: number;
  diskWriteRate: number;
  netRxRate: number;
  netTxRate: number;
  energyTotal: number;
  cpuPowerW: number | null;
  gpuPowerW: number | null;
  gpuPct: number | null;
  cpuTempC: number | null;
  gpuTempC: number | null;
  fanPct: number | null;
  batteryPct: number | null;
  onBattery: boolean;
}

export interface ProcPoint {
  at: number;
  pid: number;
  name: string;
  path: string | null;
  cpu: number;
  memory: number;
  energy: number;
  diskRate: number;
  netRate: number;
  gpu: number;
}

export interface ProcAggregate {
  name: string;
  path: string | null;
  samples: number;
  avgCpu: number;
  maxCpu: number;
  avgEnergy: number;
  energyScore: number;
  maxMemory: number;
  firstMemory: number;
  lastMemory: number;
  firstAt: number;
  lastAt: number;
}

export interface Insight {
  kind: string;
  severity: "info" | "warning" | "critical";
  title: string;
  detail: string;
  from: number;
  to: number;
  name: string | null;
  path: string | null;
}

export interface AlertRecord {
  id: number;
  at: number;
  kind: string;
  pid: number | null;
  name: string | null;
  path: string | null;
  title: string;
  body: string;
  fixes: string[];
  resolvedAt: number | null;
  resolution: string | null;
}

export interface AlertConfig {
  enabled: boolean;
  runawayCpu: boolean;
  runawayCpuPct: number;
  runawayCpuSeconds: number;
  memoryLeak: boolean;
  leakGrowthBytes: number;
  leakWindowSeconds: number;
  memoryPressure: boolean;
  pressureSeconds: number;
  hot: boolean;
  hotCelsius: number;
  hotSeconds: number;
  fans: boolean;
  fansPct: number;
  fansSeconds: number;
  batteryHog: boolean;
  batteryHogEnergy: number;
  batteryHogSeconds: number;
  diskFull: boolean;
  diskFreePct: number;
  cooldownSeconds: number;
}

export interface Settings {
  updateIntervalS: number;
  historyDays: number;
  menuBarExtra: boolean;
  launchAtLogin: boolean;
  notifications: boolean;
  autoUpdate: boolean;
  alerts: AlertConfig;
}

export interface UpdateStatus {
  current: string;
  available: { version: string; notes: string | null } | null;
  /** Unix seconds of the last finished check. */
  checkedAt: number | null;
  error: string | null;
  installing: boolean;
}

export interface HelperInfo {
  status: "installed" | "notRunning" | "notInstalled";
  version: string | null;
  connected: boolean;
  bundled: string;
}

export interface ProcessDetail {
  pid: number;
  row: ProcessRow | null;
  parentName: string | null;
  pgid: number | null;
  usage: Usage | null;
  openFiles: string[] | null;
  memoryHistory: ProcPoint[];
  bundle: string | null;
  isApp: boolean;
}

export interface Usage {
  pid: number;
  user_ns: number;
  system_ns: number;
  idle_wakeups: number;
  interrupt_wakeups: number;
  pageins: number;
  resident: number;
  footprint: number;
  peak_footprint: number;
  disk_read: number;
  disk_written: number;
  logical_writes: number;
  qos_ns: number[];
  energy_nj: number;
  billed_energy: number;
  instructions: number;
  cycles: number;
  runnable_ns: number;
  threads: number | null;
  virtual_size: number | null;
  faults: number | null;
  syscalls: number | null;
  context_switches: number | null;
  messages_sent: number | null;
  messages_received: number | null;
}

export type Tab = "overview" | "cpu" | "memory" | "energy" | "disk" | "network" | "gpu" | "history" | "alerts";
/** The pages that show a process list. */
export type ListTab = Exclude<Tab, "overview" | "history" | "alerts">;
export type Filter = "all" | "tree" | "mine" | "system" | "other" | "active" | "inactive" | "windowed" | "recent";
