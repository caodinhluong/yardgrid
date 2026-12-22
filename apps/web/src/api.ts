export const API_BASE = (import.meta.env.VITE_API_URL || 'http://localhost:8082').replace(/\/$/, '');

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
  gateInAt: string;
  gateOutAt: string | null;
  totalBilledUsd: number;
}

export interface YardMovement {
  id: string;
  containerId: string;
  containerNo: string;
  moveType: 'GATE_IN' | 'SHIFT' | 'GATE_OUT';
  fromSlot: string | null;
  toSlot: string | null;
  notes: string;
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
  blockingCount: number;
  shifts: RehandlingMove[];
  billing: DemDetInvoice;
}

export interface YardSnapshot {
  blocks: YardBlock[];
  containers: ContainerRecord[];
  movements: YardMovement[];
  kpi: {
    inYardCount: number;
    totalCapacity: number;
    occupancyPct: number;
    reeferCount: number;
    hazmatCount: number;
    overdueCount: number;
    totalBilledUsd: number;
  };
}

async function req<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(`${API_BASE}${path}`, {
    ...init,
    headers: { 'Content-Type': 'application/json', ...(init?.headers || {}) },
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    throw new Error((data as { error?: string }).error || `HTTP ${res.status}`);
  }
  return data as T;
}

export const api = {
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
    preferredSlot?: YardSlot;
  }) =>
    req<{ container: ContainerRecord; slotCode: string }>('/v1/containers/gate-in', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  getGateOutPlan: (id: string) => req<GateOutPlan>(`/v1/containers/${id}/gate-out-plan`),
  executeGateOut: (id: string) =>
    req<{ gatedOut: boolean; shiftsExecuted: number; billing: DemDetInvoice }>(
      `/v1/containers/${id}/gate-out`,
      { method: 'POST' },
    ),
};
