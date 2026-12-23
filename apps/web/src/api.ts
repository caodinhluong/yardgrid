export const API_BASE = (import.meta.env.VITE_API_URL || 'http://localhost:8082').replace(/\/$/, '');

const TOKEN_STORAGE_KEY = 'yardgrid_v2_jwt';
const USER_STORAGE_KEY = 'yardgrid_v2_user';

export type UserRole = 'VIEWER' | 'CRANE_OPERATOR' | 'YARD_PLANNER';

export interface UserProfile {
  id: string;
  email: string;
  fullName: string;
  role: UserRole;
}

export interface YardBlock {
  code: string;
  name: string;
  bays: number;
  rows: number;
  maxTiers: number;
  hasReeferPlugs: boolean;
  allowHazmat: boolean;
}

export interface ContainerRecord {
  id: string;
  containerNo: string;
  shippingLine: string;
  sizeFt: number;
  cargoType: 'DRY' | 'REEFER' | 'HAZMAT';
  weightTons: number;
  expectedPickupDays: number;
  blockCode: string | null;
  bay: number | null;
  rowNum: number | null;
  tier: number | null;
  status: string;
  onHold: boolean;
  holdReason: string | null;
  reeferSetpointC: number | null;
  lastTempC: number | null;
  tempAlert: boolean;
  gateInAt: string;
  gateOutAt: string | null;
  totalBilledUsd: number;
}

export interface YardMovement {
  id: string;
  containerId: string;
  containerNo: string;
  moveType: 'GATE_IN' | 'SHIFT' | 'RELOCATE' | 'GATE_OUT';
  fromSlot: string | null;
  toSlot: string | null;
  notes: string;
  actorEmail: string | null;
  createdAt: string;
}

export interface ReeferReading {
  id: string;
  containerId: string;
  containerNo: string;
  tempC: number;
  setpointC: number;
  powerOk: boolean;
  isExcursion: boolean;
  severity: 'OK' | 'WARNING' | 'CRITICAL';
  recordedBy: string;
  recordedAt: string;
}

export interface AuditLogEntry {
  id: string;
  actorEmail: string;
  actorRole: string;
  action: string;
  entityId: string | null;
  summary: string;
  createdAt: string;
}

export interface YardSlot {
  blockCode: string;
  bay: number;
  rowNum: number;
  tier: number;
}

export interface SlotRecommendation {
  slot: YardSlot;
  slotCode: string;
  score: number;
  reason: string;
}

export interface RehandlingMove {
  step: number;
  containerId: string;
  containerNo: string;
  fromSlot: YardSlot;
  toSlot: YardSlot;
  fromCode: string;
  toCode: string;
}

export interface DemDetInvoice {
  dwellDays: number;
  freeDays: number;
  chargeableDays: number;
  demurrageUsd: number;
  reeferPowerUsd: number;
  rehandlingMoves: number;
  rehandlingFeeUsd: number;
  gateLiftFeeUsd: number;
  totalUsd: number;
  lines: Array<{
    label: string;
    days: number;
    rateUsd: number;
    subtotalUsd: number;
  }>;
}

export interface GateOutPlan {
  targetContainer: ContainerRecord;
  blockedByHold: boolean;
  holdReason: string | null;
  blockingCount: number;
  shifts: RehandlingMove[];
  billing: DemDetInvoice;
}

export interface InvertedStackInfo {
  blockCode: string;
  bay: number;
  rowNum: number;
  stackCode: string;
  inversionPairs: number;
  earliestBuriedNo: string;
  earliestPickupDays: number;
  topContainerNo: string;
  topPickupDays: number;
}

export interface HousekeepingPlan {
  invertedStackCount: number;
  totalInversionPairs: number;
  rehandlesPrevented: number;
  invertedStacks: InvertedStackInfo[];
  moves: RehandlingMove[];
}

export interface YardSnapshot {
  blocks: YardBlock[];
  containers: ContainerRecord[];
  gatedOutContainers: ContainerRecord[];
  movements: YardMovement[];
  kpi: {
    inYardCount: number;
    totalCapacity: number;
    occupancyPct: number;
    reeferCount: number;
    hazmatCount: number;
    overdueCount: number;
    onHoldCount: number;
    reeferAlertCount: number;
    invertedStackCount: number;
    totalBilledUsd: number;
  };
}

export function getStoredToken(): string | null {
  try {
    return localStorage.getItem(TOKEN_STORAGE_KEY);
  } catch {
    return null;
  }
}

export function getStoredUser(): UserProfile | null {
  try {
    const raw = localStorage.getItem(USER_STORAGE_KEY);
    return raw ? (JSON.parse(raw) as UserProfile) : null;
  } catch {
    return null;
  }
}

export function saveAuthSession(token: string, user: UserProfile): void {
  try {
    localStorage.setItem(TOKEN_STORAGE_KEY, token);
    localStorage.setItem(USER_STORAGE_KEY, JSON.stringify(user));
  } catch {
    // ignore storage errors in restricted contexts
  }
}

export function clearAuthSession(): void {
  try {
    localStorage.removeItem(TOKEN_STORAGE_KEY);
    localStorage.removeItem(USER_STORAGE_KEY);
  } catch {
    // ignore
  }
}

export function roleAtLeast(role: UserRole | undefined, min: UserRole): boolean {
  const rank: Record<UserRole, number> = {
    VIEWER: 1,
    CRANE_OPERATOR: 2,
    YARD_PLANNER: 3,
  };
  if (!role) return false;
  return rank[role] >= rank[min];
}

export function buildSseUrl(token: string): string {
  return `${API_BASE}/v1/events/stream?token=${encodeURIComponent(token)}`;
}

async function req<T>(path: string, init?: RequestInit): Promise<T> {
  const token = getStoredToken();
  const headers: Record<string, string> = {
    'Content-Type': 'application/json',
    ...((init?.headers as Record<string, string>) || {}),
  };
  if (token) {
    headers.Authorization = `Bearer ${token}`;
  }
  const res = await fetch(`${API_BASE}${path}`, {
    ...init,
    headers,
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    throw new Error((data as { error?: string }).error || `HTTP ${res.status}`);
  }
  return data as T;
}

export const api = {
  login: (email: string, password: string) =>
    req<{ token: string; user: UserProfile }>('/v1/auth/login', {
      method: 'POST',
      body: JSON.stringify({ email, password }),
    }),
  getMe: () => req<UserProfile>('/v1/auth/me'),
  getYard: () => req<YardSnapshot>('/v1/yard'),
  recommendSlot: (payload: {
    sizeFt: number;
    cargoType: string;
    weightTons: number;
    expectedPickupDays: number;
  }) =>
    req<{ recommendation: SlotRecommendation }>('/v1/containers/recommend-slot', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  gateIn: (payload: {
    containerNo?: string;
    shippingLine: string;
    sizeFt: number;
    cargoType: string;
    weightTons: number;
    expectedPickupDays: number;
    reeferSetpointC?: number;
    preferredSlot?: YardSlot;
  }) =>
    req<{ container: ContainerRecord; slotCode: string }>('/v1/containers/gate-in', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  relocateContainer: (
    id: string,
    payload: { blockCode: string; bay: number; rowNum: number; notes?: string },
  ) =>
    req<{ container: ContainerRecord; fromSlot: string; toSlot: string }>(
      `/v1/containers/${id}/relocate`,
      {
        method: 'POST',
        body: JSON.stringify(payload),
      },
    ),
  setHold: (id: string, payload: { onHold: boolean; reason?: string }) =>
    req<{ container: ContainerRecord }>(`/v1/containers/${id}/hold`, {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  getGateOutPlan: (id: string) => req<GateOutPlan>(`/v1/containers/${id}/gate-out-plan`),
  executeGateOut: (id: string) =>
    req<{ gatedOut: boolean; containerNo: string; shiftsExecuted: number; billing: DemDetInvoice }>(
      `/v1/containers/${id}/gate-out`,
      { method: 'POST' },
    ),
  getReeferReadings: () => req<{ readings: ReeferReading[] }>('/v1/reefer/readings'),
  logReeferReading: (id: string, payload: { tempC: number; powerOk?: boolean }) =>
    req<{
      reading: ReeferReading;
      evaluation: { isExcursion: boolean; deltaC: number; severity: string };
    }>(`/v1/containers/${id}/reefer-log`, {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  getHousekeepingPlan: () => req<HousekeepingPlan>('/v1/yard/housekeeping/plan'),
  executeHousekeeping: () =>
    req<{
      executed: boolean;
      movesExecuted: number;
      rehandlesPrevented: number;
      moves: RehandlingMove[];
    }>('/v1/yard/housekeeping/execute', { method: 'POST' }),
  getAuditLogs: () => req<{ logs: AuditLogEntry[] }>('/v1/audit-logs'),
  downloadCsv: async (path: '/v1/yard/manifest.csv' | '/v1/movements.csv', filename: string) => {
    const token = getStoredToken();
    const res = await fetch(`${API_BASE}${path}`, {
      headers: token ? { Authorization: `Bearer ${token}` } : {},
    });
    if (!res.ok) {
      throw new Error(`CSV download failed (HTTP ${res.status})`);
    }
    const text = await res.text();
    const blob = new Blob([text], { type: 'text/csv;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    URL.revokeObjectURL(url);
    return text;
  },
};
