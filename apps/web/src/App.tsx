import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  ArrowRight,
  Box,
  Compass,
  DollarSign,
  FileText,
  Layers,
  Lock,
  LogOut,
  Move,
  PlusCircle,
  Radio,
  RefreshCw,
  Search,
  ShieldAlert,
  Snowflake,
  Truck,
  Unlock,
} from 'lucide-react';
import {
  api,
  buildSseUrl,
  clearAuthSession,
  getStoredToken,
  getStoredUser,
  roleAtLeast,
  type AuditLogEntry,
  type ContainerRecord,
  type GateOutPlan,
  type HousekeepingPlan,
  type ReeferReading,
  type SlotRecommendation,
  type UserProfile,
  type YardSnapshot,
} from './api.js';
import { AuthGate } from './components/AuthGate.js';
import { BayElevationView } from './components/BayElevationView.js';
import { HistoryAuditPanel } from './components/HistoryAuditPanel.js';
import { HousekeepingPanel } from './components/HousekeepingPanel.js';
import { ReeferMonitor } from './components/ReeferMonitor.js';
import { YardMapCanvas } from './components/YardMapCanvas.js';

type ActiveTab = 'yard' | 'housekeeping' | 'reefer' | 'history';
type StatusFilter = 'ALL' | 'ON_HOLD' | 'OVERDUE' | 'REEFER_ALERT';

export function App() {
  const [token, setToken] = useState<string | null>(() => getStoredToken());
  const [user, setUser] = useState<UserProfile | null>(() => getStoredUser());
  const [sseConnected, setSseConnected] = useState(false);

  const [activeTab, setActiveTab] = useState<ActiveTab>('yard');
  const [yard, setYard] = useState<YardSnapshot | null>(null);
  const [housekeeping, setHousekeeping] = useState<HousekeepingPlan | null>(null);
  const [reeferReadings, setReeferReadings] = useState<ReeferReading[]>([]);
  const [auditLogs, setAuditLogs] = useState<AuditLogEntry[]>([]);

  const [selectedBay, setSelectedBay] = useState({ blockCode: 'A', bay: 1 });
  const [selectedContainer, setSelectedContainer] = useState<ContainerRecord | null>(null);
  const [gateOutPlan, setGateOutPlan] = useState<GateOutPlan | null>(null);
  const [recommendation, setRecommendation] = useState<SlotRecommendation | null>(null);

  const [searchQuery, setSearchQuery] = useState('');
  const [statusFilter, setStatusFilter] = useState<StatusFilter>('ALL');

  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  // Smart Gate-In form state
  const [customContainerNo, setCustomContainerNo] = useState('');
  const [line, setLine] = useState('MAERSK');
  const [sizeFt, setSizeFt] = useState(40);
  const [cargoType, setCargoType] = useState<'DRY' | 'REEFER' | 'HAZMAT'>('DRY');
  const [weightTons, setWeightTons] = useState(21.5);
  const [pickupDays, setPickupDays] = useState(2);
  const [reeferSetpoint, setReeferSetpoint] = useState(-18.0);

  // Container Hold & Manual Relocate form state
  const [holdReasonInput, setHoldReasonInput] = useState('Customs Manifest Verification');
  const [relocBlock, setRelocBlock] = useState('A');
  const [relocBay, setRelocBay] = useState(2);
  const [relocRow, setRelocRow] = useState(3);

  const handleLogout = useCallback(() => {
    clearAuthSession();
    setToken(null);
    setUser(null);
    setYard(null);
    setHousekeeping(null);
    setReeferReadings([]);
    setAuditLogs([]);
    setSelectedContainer(null);
    setGateOutPlan(null);
    setSseConnected(false);
  }, []);

  const loadAllData = useCallback(async () => {
    if (!token || !user) return;
    try {
      const [snap, hk, reeferRes] = await Promise.all([
        api.getYard(),
        api.getHousekeepingPlan(),
        api.getReeferReadings(),
      ]);
      setYard(snap);
      setHousekeeping(hk);
      setReeferReadings(reeferRes.readings);
      if (roleAtLeast(user.role, 'YARD_PLANNER')) {
        const auditRes = await api.getAuditLogs();
        setAuditLogs(auditRes.logs);
      } else {
        setAuditLogs([]);
      }
      setError(null);
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Unable to reach Rust YardGrid API';
      if (msg.toLowerCase().includes('jwt') || msg.toLowerCase().includes('token')) {
        handleLogout();
      } else {
        setError(msg);
      }
    }
  }, [token, user, handleLogout]);

  useEffect(() => {
    if (!token || !user) return;
    void loadAllData();
  }, [token, user, loadAllData]);

  // Real-time Axum SSE stream subscription
  useEffect(() => {
    if (!token || !user) return;
    if (typeof EventSource === 'undefined') return;

    const es = new EventSource(buildSseUrl(token));
    es.addEventListener('connected', () => {
      setSseConnected(true);
    });
    es.addEventListener('yard_event', () => {
      void loadAllData();
    });
    es.onerror = () => {
      setSseConnected(false);
    };

    return () => {
      es.close();
      setSseConnected(false);
    };
  }, [token, user, loadAllData]);

  const handleInspectContainer = useCallback(async (c: ContainerRecord) => {
    setSelectedContainer(c);
    setGateOutPlan(null);
    if (c.blockCode) setRelocBlock(c.blockCode);
    setRelocBay(c.bay ?? 1);
    setRelocRow(c.rowNum === 1 ? 2 : 1);
    try {
      const plan = await api.getGateOutPlan(c.id);
      setGateOutPlan(plan);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to compute rehandling plan');
    }
  }, []);

  const matchedContainers = useMemo(() => {
    if (!yard) return [];
    const q = searchQuery.trim().toUpperCase();
    return yard.containers.filter((c) => {
      const matchesText =
        !q ||
        c.containerNo.toUpperCase().includes(q) ||
        c.shippingLine.toUpperCase().includes(q) ||
        c.cargoType.toUpperCase().includes(q);
      if (!matchesText) return false;
      if (statusFilter === 'ON_HOLD') return c.onHold;
      if (statusFilter === 'REEFER_ALERT') return c.tempAlert;
      if (statusFilter === 'OVERDUE') {
        const dwell = (Date.now() - new Date(c.gateInAt).getTime()) / 86_400_000;
        return dwell > (c.cargoType === 'DRY' ? 5 : 3);
      }
      return true;
    });
  }, [yard, searchQuery, statusFilter]);

  const highlightedIds = useMemo(() => {
    if (!searchQuery.trim() && statusFilter === 'ALL') return new Set<string>();
    return new Set(matchedContainers.map((c) => c.id));
  }, [matchedContainers, searchQuery, statusFilter]);

  const handleRecommend = async () => {
    setBusy(true);
    setError(null);
    try {
      const res = await api.recommendSlot({
        sizeFt,
        cargoType,
        weightTons,
        expectedPickupDays: pickupDays,
      });
      setRecommendation(res.recommendation);
      setSelectedBay({
        blockCode: res.recommendation.slot.blockCode,
        bay: res.recommendation.slot.bay,
      });
      setNotice(
        `Rust EDT Optimizer recommends ${res.recommendation.slotCode} (score ${res.recommendation.score}: ${res.recommendation.reason})`,
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Slot optimization failed');
    } finally {
      setBusy(false);
    }
  };

  const handleGateIn = async () => {
    setBusy(true);
    setError(null);
    try {
      const res = await api.gateIn({
        containerNo: customContainerNo.trim() || undefined,
        shippingLine: line,
        sizeFt,
        cargoType,
        weightTons,
        expectedPickupDays: pickupDays,
        reeferSetpointC: cargoType === 'REEFER' ? reeferSetpoint : undefined,
        preferredSlot: recommendation?.slot,
      });
      setNotice(`Gated-in ${res.container.containerNo} (ISO 6346 valid) at ${res.slotCode}`);
      setCustomContainerNo('');
      setRecommendation(null);
      await loadAllData();
      if (res.container.blockCode && res.container.bay) {
        setSelectedBay({ blockCode: res.container.blockCode, bay: res.container.bay });
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Gate-in failed');
    } finally {
      setBusy(false);
    }
  };

  const handleToggleHold = async () => {
    if (!selectedContainer) return;
    setBusy(true);
    setError(null);
    try {
      const nextHold = !selectedContainer.onHold;
      const res = await api.setHold(selectedContainer.id, {
        onHold: nextHold,
        reason: nextHold ? holdReasonInput : undefined,
      });
      setNotice(
        nextHold
          ? `Placed Customs Hold on ${res.container.containerNo}`
          : `Released Customs Hold on ${res.container.containerNo}`,
      );
      await loadAllData();
      await handleInspectContainer(res.container);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Customs Hold update failed');
    } finally {
      setBusy(false);
    }
  };

  const handleManualRelocate = async () => {
    if (!selectedContainer) return;
    setBusy(true);
    setError(null);
    try {
      const res = await api.relocateContainer(selectedContainer.id, {
        blockCode: relocBlock,
        bay: relocBay,
        rowNum: relocRow,
      });
      setNotice(`Relocated ${res.container.containerNo}: ${res.fromSlot} → ${res.toSlot}`);
      await loadAllData();
      if (res.container.blockCode && res.container.bay) {
        setSelectedBay({ blockCode: res.container.blockCode, bay: res.container.bay });
      }
      await handleInspectContainer(res.container);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Manual crane relocate failed');
    } finally {
      setBusy(false);
    }
  };

  const handleExecuteGateOut = async () => {
    if (!selectedContainer) return;
    setBusy(true);
    setError(null);
    try {
      const res = await api.executeGateOut(selectedContainer.id);
      setNotice(
        `Executed ${res.shiftsExecuted} crane rehandling shift(s) & gated out ${selectedContainer.containerNo} · Billed $${res.billing.totalUsd.toFixed(2)}`,
      );
      setSelectedContainer(null);
      setGateOutPlan(null);
      await loadAllData();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Gate-out failed');
    } finally {
      setBusy(false);
    }
  };

  const handleExecuteHousekeeping = async () => {
    setBusy(true);
    setError(null);
    try {
      const res = await api.executeHousekeeping();
      setNotice(
        `Pre-Marshaling complete: ${res.movesExecuted} RTG moves executed, ${res.rehandlesPrevented} future rehandles prevented`,
      );
      setSelectedContainer(null);
      setGateOutPlan(null);
      await loadAllData();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Housekeeping execution failed');
    } finally {
      setBusy(false);
    }
  };

  const handleLogReefer = async (containerId: string, tempC: number, powerOk: boolean) => {
    setBusy(true);
    setError(null);
    try {
      const res = await api.logReeferReading(containerId, { tempC, powerOk });
      setNotice(
        `Logged ${res.reading.containerNo}: ${res.reading.tempC.toFixed(1)}°C (${res.evaluation.severity})`,
      );
      await loadAllData();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to log reefer telemetry');
    } finally {
      setBusy(false);
    }
  };

  const handleDownloadCsv = async (
    path: '/v1/yard/manifest.csv' | '/v1/movements.csv',
    filename: string,
  ) => {
    try {
      await api.downloadCsv(path, filename);
      setNotice(`Downloaded ${filename}`);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'CSV export failed');
    }
  };

  if (!token || !user) {
    return (
      <AuthGate
        onAuthenticated={(newToken, newUser) => {
          setToken(newToken);
          setUser(newUser);
        }}
      />
    );
  }

  const canOperateCrane = roleAtLeast(user.role, 'CRANE_OPERATOR');
  const canPlan = roleAtLeast(user.role, 'YARD_PLANNER');
  const activeBlock = yard?.blocks.find((b) => b.code === selectedBay.blockCode);
  const activeReefers = (yard?.containers ?? []).filter((c) => c.cargoType === 'REEFER');

  return (
    <div className="min-h-screen bg-[#060a12] text-slate-100">
      <header className="sticky top-0 z-30 border-b border-slate-800/90 bg-[#060a12]/90 backdrop-blur-md">
        <div className="mx-auto flex max-w-7xl flex-wrap items-center justify-between gap-3 px-5 py-3">
          <div className="flex items-center gap-3">
            <div className="flex h-8 w-8 items-center justify-center rounded-lg border border-amber-500/40 bg-amber-500/15 text-amber-400">
              <Box className="h-4 w-4" />
            </div>
            <div>
              <div className="flex items-center gap-2">
                <span className="font-semibold tracking-tight text-white">YardGrid</span>
                <span className="rounded bg-slate-800 px-1.5 py-0.5 font-mono text-[10px] text-amber-300">
                  v2.0 · Rust Axum TOS
                </span>
                <span
                  data-testid="sse-status"
                  className={`inline-flex items-center gap-1 rounded px-1.5 py-0.5 font-mono text-[10px] ${
                    sseConnected
                      ? 'bg-emerald-500/15 text-emerald-300 border border-emerald-500/30'
                      : 'bg-slate-800 text-slate-400'
                  }`}
                >
                  <Radio className="h-2.5 w-2.5" />
                  {sseConnected ? 'LIVE SSE' : 'POLLING'}
                </span>
              </div>
              <p className="text-[11px] text-slate-400">
                Hai Phong ICD · Advisory-Locked 2D Yard Map, Pre-Marshaling &amp; Cold-Chain Telemetry
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <div className="rounded-lg border border-slate-800 bg-slate-900 px-3 py-1.5 text-xs">
              <span className="text-slate-300 font-medium">{user.fullName}</span>
              <span
                data-testid="user-role-badge"
                className="ml-2 rounded bg-slate-800 px-1.5 py-0.5 font-mono text-[10px] font-bold text-emerald-300"
              >
                {user.role}
              </span>
            </div>
            <button
              type="button"
              onClick={() => void loadAllData()}
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs text-slate-200 hover:bg-slate-800"
            >
              <RefreshCw className="h-3.5 w-3.5" /> Refresh
            </button>
            <button
              type="button"
              data-testid="sign-out-btn"
              onClick={handleLogout}
              className="inline-flex items-center gap-1.5 rounded-lg border border-rose-500/40 bg-rose-950/30 px-3 py-1.5 text-xs text-rose-200 hover:bg-rose-950/60"
            >
              <LogOut className="h-3.5 w-3.5" /> Switch Role
            </button>
          </div>
        </div>

        {/* 4 Operational Tabs */}
        <div className="mx-auto max-w-7xl px-5 flex flex-wrap gap-1 border-t border-slate-800/70 pt-2">
          {(
            [
              { id: 'yard', label: 'Yard Map & Crane', icon: Compass },
              {
                id: 'housekeeping',
                label: `Housekeeping (${yard?.kpi.invertedStackCount ?? 0})`,
                icon: Layers,
              },
              {
                id: 'reefer',
                label: `Reefer Telemetry (${yard?.kpi.reeferAlertCount ?? 0} Alert)`,
                icon: Snowflake,
              },
              { id: 'history', label: 'History, Audit & CSV', icon: FileText },
            ] as const
          ).map((t) => {
            const Icon = t.icon;
            const active = activeTab === t.id;
            return (
              <button
                key={t.id}
                type="button"
                data-testid={`tab-${t.id}`}
                onClick={() => setActiveTab(t.id)}
                className={`inline-flex items-center gap-1.5 rounded-t-lg px-3.5 py-2 text-xs font-semibold transition-colors ${
                  active
                    ? 'bg-slate-900 text-emerald-300 border-t border-x border-slate-800'
                    : 'text-slate-400 hover:text-slate-200'
                }`}
              >
                <Icon className="h-3.5 w-3.5" /> {t.label}
              </button>
            );
          })}
        </div>
      </header>

      <main className="mx-auto max-w-7xl px-5 py-6 space-y-5">
        {error && (
          <div
            data-testid="error-banner"
            className="rounded-xl border border-rose-500/40 bg-rose-950/30 p-3.5 text-xs text-rose-200"
          >
            {error}
          </div>
        )}
        {notice && (
          <div
            data-testid="notice-banner"
            className="rounded-xl border border-emerald-500/40 bg-emerald-950/30 p-3.5 font-mono text-xs text-emerald-200"
          >
            {notice}
          </div>
        )}

        {yard && (
          <>
            {/* 6-Card Operational KPI Strip */}
            <section className="grid grid-cols-2 md:grid-cols-3 lg:grid-cols-6 gap-3">
              <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-3.5">
                <div className="text-[11px] text-slate-400">In Yard / Capacity</div>
                <div
                  data-testid="kpi-in-yard"
                  className="mt-1 font-mono text-xl font-bold text-white"
                >
                  {yard.kpi.inYardCount}
                  <span className="text-xs font-normal text-slate-400">
                    /{yard.kpi.totalCapacity} ({yard.kpi.occupancyPct}%)
                  </span>
                </div>
              </div>
              <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-3.5">
                <div className="text-[11px] text-slate-400">Reefer / Hazmat</div>
                <div className="mt-1 font-mono text-lg font-bold text-sky-300">
                  {yard.kpi.reeferCount} RF ·{' '}
                  <span className="text-amber-300">{yard.kpi.hazmatCount} HZ</span>
                </div>
              </div>
              <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-3.5">
                <div className="text-[11px] text-slate-400">Customs Holds</div>
                <div
                  data-testid="kpi-on-hold"
                  className="mt-1 font-mono text-xl font-bold text-amber-400"
                >
                  {yard.kpi.onHoldCount}
                </div>
              </div>
              <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-3.5">
                <div className="text-[11px] text-slate-400">Reefer Alerts</div>
                <div
                  data-testid="kpi-reefer-alerts"
                  className="mt-1 font-mono text-xl font-bold text-rose-400"
                >
                  {yard.kpi.reeferAlertCount}
                </div>
              </div>
              <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-3.5">
                <div className="text-[11px] text-slate-400">Inverted Stacks</div>
                <div
                  data-testid="kpi-inverted-stacks"
                  className="mt-1 font-mono text-xl font-bold text-orange-300"
                >
                  {yard.kpi.invertedStackCount}
                </div>
              </div>
              <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-3.5">
                <div className="text-[11px] text-slate-400">Billed DEM/DET</div>
                <div
                  data-testid="kpi-total-billed"
                  className="mt-1 font-mono text-xl font-bold text-emerald-400"
                >
                  ${yard.kpi.totalBilledUsd.toFixed(2)}
                </div>
              </div>
            </section>

            {activeTab === 'yard' && (
              <>
                {/* Search & Canvas Quick Filter Bar */}
                <section className="rounded-xl border border-slate-800 bg-slate-900/60 p-3.5 space-y-2.5">
                  <div className="flex flex-wrap items-center gap-3">
                    <div className="relative flex-1 min-w-[220px]">
                      <Search className="h-3.5 w-3.5 text-slate-400 absolute left-3 top-2.5" />
                      <input
                        data-testid="yard-search-input"
                        type="text"
                        placeholder="Search ISO 6346 container no, shipping line, or cargo..."
                        value={searchQuery}
                        onChange={(e) => setSearchQuery(e.target.value)}
                        className="w-full rounded-lg border border-slate-700 bg-slate-950 pl-8 pr-3 py-1.5 text-xs text-white placeholder:text-slate-500"
                      />
                    </div>
                    <div className="flex flex-wrap gap-1.5">
                      {(
                        [
                          { id: 'ALL', label: 'All' },
                          { id: 'ON_HOLD', label: 'Customs Hold' },
                          { id: 'OVERDUE', label: 'Overdue' },
                          { id: 'REEFER_ALERT', label: 'Reefer Alert' },
                        ] as const
                      ).map((f) => (
                        <button
                          key={f.id}
                          type="button"
                          onClick={() => setStatusFilter(f.id)}
                          className={`rounded-lg px-2.5 py-1.5 text-xs font-medium ${
                            statusFilter === f.id
                              ? 'bg-emerald-500 text-slate-950 font-bold'
                              : 'border border-slate-700 bg-slate-950 text-slate-300 hover:bg-slate-800'
                          }`}
                        >
                          {f.label}
                        </button>
                      ))}
                    </div>
                  </div>

                  {(searchQuery.trim() !== '' || statusFilter !== 'ALL') && (
                    <div className="flex flex-wrap items-center gap-1.5 text-xs">
                      <span className="text-slate-400">{matchedContainers.length} match(es):</span>
                      {matchedContainers.slice(0, 8).map((c) => (
                        <button
                          key={c.id}
                          type="button"
                          onClick={() => {
                            if (c.blockCode && c.bay) {
                              setSelectedBay({ blockCode: c.blockCode, bay: c.bay });
                            }
                            void handleInspectContainer(c);
                          }}
                          className="rounded border border-yellow-500/40 bg-yellow-950/30 px-2 py-0.5 font-mono text-[11px] text-yellow-200 hover:bg-yellow-900/40"
                        >
                          {c.containerNo} ({c.blockCode}-{String(c.bay ?? 0).padStart(2, '0')})
                        </button>
                      ))}
                    </div>
                  )}
                </section>

                {/* Interactive Top-Down 2D Canvas Yard Map */}
                <section className="space-y-2">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <h2 className="flex items-center gap-2 text-sm font-semibold text-white">
                      <Compass className="h-4 w-4 text-emerald-400" />
                      Interactive 2D Yard Map (Click any Bay to inspect vertical Tier 1–4 stacks)
                    </h2>
                    <div className="flex flex-wrap items-center gap-3 text-[11px] text-slate-400">
                      <span className="flex items-center gap-1">
                        <span className="h-2.5 w-2.5 rounded-full bg-rose-500" /> Overdue
                      </span>
                      <span className="flex items-center gap-1">
                        <span className="h-2.5 w-2.5 rounded-sm bg-amber-500" /> Customs Hold
                      </span>
                      <span className="flex items-center gap-1">
                        <span className="h-2.5 w-2.5 rounded-full bg-sky-400 ring-1 ring-rose-500" /> Reefer Alert
                      </span>
                      <span className="flex items-center gap-1">
                        <span className="h-2.5 w-2.5 rounded-sm border border-emerald-400" /> Recommended
                      </span>
                    </div>
                  </div>
                  <YardMapCanvas
                    blocks={yard.blocks}
                    containers={yard.containers}
                    selectedBay={selectedBay}
                    recommendedSlot={recommendation?.slot ?? null}
                    highlightedIds={highlightedIds}
                    onSelectBay={(blockCode, bay) => setSelectedBay({ blockCode, bay })}
                  />
                </section>

                {/* Bay Elevation + Container Inspector / Smart Gate-In */}
                <section className="grid grid-cols-1 lg:grid-cols-12 gap-5">
                  <div className="lg:col-span-7 space-y-5">
                    <BayElevationView
                      block={activeBlock}
                      bay={selectedBay.bay}
                      containers={yard.containers}
                      selectedContainerId={selectedContainer?.id ?? null}
                      highlightedIds={highlightedIds}
                      onSelectContainer={(c) => void handleInspectContainer(c)}
                    />
                  </div>

                  <div className="lg:col-span-5 space-y-5">
                    {gateOutPlan && selectedContainer && (
                      <div
                        data-testid="container-inspector"
                        className="rounded-xl border border-emerald-500/40 bg-slate-900/80 p-5 space-y-4"
                      >
                        <div className="flex items-center justify-between gap-2">
                          <div>
                            <span className="font-mono text-xs text-emerald-400">
                              CONTAINER INSPECTOR &amp; REHANDLING PLAN
                            </span>
                            <h3 className="text-base font-bold text-white">
                              {gateOutPlan.targetContainer.containerNo} (
                              {gateOutPlan.targetContainer.shippingLine})
                            </h3>
                          </div>
                          <span className="rounded bg-slate-800 px-2 py-1 font-mono text-xs text-amber-300">
                            {gateOutPlan.blockingCount} shift
                            {gateOutPlan.blockingCount === 1 ? '' : 's'}
                          </span>
                        </div>

                        {gateOutPlan.blockedByHold && (
                          <div
                            data-testid="hold-blocked-banner"
                            className="rounded-lg border border-amber-500/50 bg-amber-950/40 p-3 text-xs text-amber-200 flex items-start gap-2"
                          >
                            <ShieldAlert className="h-4 w-4 shrink-0 mt-0.5 text-amber-400" />
                            <div>
                              <div className="font-bold">Gate-Out Blocked by Customs Hold</div>
                              <div>{gateOutPlan.holdReason || 'Customs Inspection Hold'}</div>
                            </div>
                          </div>
                        )}

                        {gateOutPlan.shifts.length > 0 ? (
                          <div className="space-y-1.5">
                            <div className="text-[11px] font-semibold uppercase text-amber-300">
                              Required Top-Down RTG Crane Moves
                            </div>
                            {gateOutPlan.shifts.map((s) => (
                              <div
                                key={s.step}
                                className="flex items-center justify-between rounded-lg border border-amber-500/30 bg-amber-950/20 px-3 py-2 font-mono text-xs"
                              >
                                <span>
                                  #{s.step} {s.containerNo}
                                </span>
                                <span className="flex items-center gap-1 text-amber-300">
                                  {s.fromCode} <ArrowRight className="h-3 w-3" /> {s.toCode}
                                </span>
                              </div>
                            ))}
                          </div>
                        ) : (
                          <p className="text-xs text-emerald-300">
                            Top of stack — 0 rehandling moves required!
                          </p>
                        )}

                        <div className="rounded-lg border border-slate-800 bg-slate-950 p-3 space-y-1.5 text-xs">
                          <div className="flex items-center gap-1.5 font-semibold text-slate-200 mb-1">
                            <DollarSign className="h-3.5 w-3.5 text-emerald-400" />
                            DEM/DET Invoice ({gateOutPlan.billing.dwellDays}d dwell ·{' '}
                            {gateOutPlan.billing.freeDays}d free)
                          </div>
                          {gateOutPlan.billing.lines.map((l, i) => (
                            <div key={i} className="flex justify-between text-[11px] text-slate-400">
                              <span>{l.label}</span>
                              <span className="font-mono text-slate-200">
                                ${l.subtotalUsd.toFixed(2)}
                              </span>
                            </div>
                          ))}
                          <div className="flex justify-between border-t border-slate-800 pt-1.5 font-bold text-white">
                            <span>Total Gate-Out Charge</span>
                            <span
                              data-testid="invoice-total-usd"
                              className="font-mono text-emerald-400"
                            >
                              ${gateOutPlan.billing.totalUsd.toFixed(2)}
                            </span>
                          </div>
                        </div>

                        <button
                          type="button"
                          data-testid="execute-gate-out-btn"
                          disabled={busy || !canOperateCrane || gateOutPlan.blockedByHold}
                          onClick={() => void handleExecuteGateOut()}
                          className="w-full inline-flex items-center justify-center gap-2 rounded-lg bg-emerald-500 py-2.5 text-xs font-bold text-slate-950 hover:bg-emerald-400 disabled:opacity-40"
                        >
                          {!canOperateCrane || gateOutPlan.blockedByHold ? (
                            <Lock className="h-4 w-4" />
                          ) : (
                            <LogOut className="h-4 w-4" />
                          )}
                          {gateOutPlan.blockedByHold
                            ? 'Blocked by Customs Hold'
                            : !canOperateCrane
                              ? 'Crane Operator Role Required'
                              : `Execute ${gateOutPlan.shifts.length} Shift(s) & Gate-Out Container`}
                        </button>

                        {/* Customs Hold Control (YARD_PLANNER) */}
                        <div className="rounded-lg border border-slate-800 bg-slate-950/70 p-3 space-y-2">
                          <div className="text-[11px] font-semibold uppercase text-slate-400">
                            Customs / Quarantine Hold (Planner)
                          </div>
                          {!selectedContainer.onHold && (
                            <input
                              type="text"
                              data-testid="hold-reason-input"
                              value={holdReasonInput}
                              onChange={(e) => setHoldReasonInput(e.target.value)}
                              className="w-full rounded border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs text-white"
                              placeholder="Hold reason..."
                            />
                          )}
                          <button
                            type="button"
                            data-testid="toggle-hold-btn"
                            disabled={busy || !canPlan}
                            onClick={() => void handleToggleHold()}
                            className={`w-full inline-flex items-center justify-center gap-1.5 rounded-lg py-2 text-xs font-semibold disabled:opacity-40 ${
                              selectedContainer.onHold
                                ? 'border border-emerald-500/40 bg-emerald-500/15 text-emerald-200 hover:bg-emerald-500/25'
                                : 'border border-amber-500/40 bg-amber-500/15 text-amber-200 hover:bg-amber-500/25'
                            }`}
                          >
                            {selectedContainer.onHold ? (
                              <>
                                <Unlock className="h-3.5 w-3.5" /> Release Customs Hold
                              </>
                            ) : (
                              <>
                                <Lock className="h-3.5 w-3.5" /> Place Customs Hold
                              </>
                            )}
                          </button>
                        </div>

                        {/* Manual RTG Relocate (Top-of-stack only) */}
                        <div className="rounded-lg border border-slate-800 bg-slate-950/70 p-3 space-y-2">
                          <div className="text-[11px] font-semibold uppercase text-slate-400">
                            Manual RTG Crane Relocate (Top Tier)
                          </div>
                          <div className="grid grid-cols-3 gap-2 text-xs">
                            <select
                              value={relocBlock}
                              onChange={(e) => setRelocBlock(e.target.value)}
                              className="rounded border border-slate-700 bg-slate-900 px-2 py-1.5 font-mono text-white"
                            >
                              {yard.blocks.map((b) => (
                                <option key={b.code} value={b.code}>
                                  Block {b.code}
                                </option>
                              ))}
                            </select>
                            <input
                              type="number"
                              min={1}
                              max={6}
                              value={relocBay}
                              onChange={(e) => setRelocBay(Number(e.target.value))}
                              className="rounded border border-slate-700 bg-slate-900 px-2 py-1.5 font-mono text-white"
                              aria-label="Destination Bay"
                            />
                            <input
                              type="number"
                              min={1}
                              max={4}
                              value={relocRow}
                              onChange={(e) => setRelocRow(Number(e.target.value))}
                              className="rounded border border-slate-700 bg-slate-900 px-2 py-1.5 font-mono text-white"
                              aria-label="Destination Row"
                            />
                          </div>
                          <button
                            type="button"
                            data-testid="relocate-btn"
                            disabled={busy || !canOperateCrane}
                            onClick={() => void handleManualRelocate()}
                            className="w-full inline-flex items-center justify-center gap-1.5 rounded-lg border border-sky-500/40 bg-sky-500/15 py-2 text-xs font-semibold text-sky-200 hover:bg-sky-500/25 disabled:opacity-40"
                          >
                            <Move className="h-3.5 w-3.5" /> Relocate to {relocBlock}-
                            {String(relocBay).padStart(2, '0')}-{String(relocRow).padStart(2, '0')}
                          </button>
                        </div>
                      </div>
                    )}

                    {/* Smart Gate-In Panel */}
                    <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-5 space-y-3.5">
                      <div className="flex items-center justify-between">
                        <div className="flex items-center gap-2 text-sm font-semibold text-white">
                          <Truck className="h-4 w-4 text-sky-400" />
                          Smart Gate-In &amp; Rust EDT Optimizer
                        </div>
                        {!canOperateCrane && (
                          <span className="rounded bg-slate-800 px-2 py-0.5 font-mono text-[10px] text-amber-300">
                            READ-ONLY
                          </span>
                        )}
                      </div>

                      <div className="grid grid-cols-2 gap-3 text-xs">
                        <div className="col-span-2">
                          <label className="block text-slate-400 mb-1">
                            ISO 6346 Container No (optional — auto-generated if blank)
                          </label>
                          <input
                            type="text"
                            data-testid="gatein-container-no"
                            placeholder="e.g. CSQU3054383"
                            value={customContainerNo}
                            onChange={(e) => setCustomContainerNo(e.target.value)}
                            className="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 font-mono text-white"
                          />
                        </div>
                        <div>
                          <label className="block text-slate-400 mb-1">Shipping Line</label>
                          <select
                            value={line}
                            onChange={(e) => setLine(e.target.value)}
                            className="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-white"
                          >
                            <option>MAERSK</option>
                            <option>MSC</option>
                            <option>CMA CGM</option>
                            <option>COSCO</option>
                            <option>ONE</option>
                            <option>EVERGREEN</option>
                          </select>
                        </div>
                        <div>
                          <label className="block text-slate-400 mb-1">Size / Type</label>
                          <div className="grid grid-cols-2 gap-1.5">
                            <select
                              value={sizeFt}
                              onChange={(e) => setSizeFt(Number(e.target.value))}
                              className="rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-white"
                            >
                              <option value={40}>40ft</option>
                              <option value={20}>20ft</option>
                            </select>
                            <select
                              value={cargoType}
                              onChange={(e) => setCargoType(e.target.value as typeof cargoType)}
                              className="rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-white"
                            >
                              <option value="DRY">DRY</option>
                              <option value="REEFER">REEFER</option>
                              <option value="HAZMAT">HAZMAT</option>
                            </select>
                          </div>
                        </div>
                        <div>
                          <label className="block text-slate-400 mb-1">Gross Weight (tons)</label>
                          <input
                            type="number"
                            step="0.5"
                            value={weightTons}
                            onChange={(e) => setWeightTons(Number(e.target.value))}
                            className="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 font-mono text-white"
                          />
                        </div>
                        <div>
                          <label className="block text-slate-400 mb-1">Expected Pickup (days)</label>
                          <input
                            type="number"
                            min={1}
                            max={30}
                            value={pickupDays}
                            onChange={(e) => setPickupDays(Number(e.target.value))}
                            className="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 font-mono text-white"
                          />
                        </div>
                        {cargoType === 'REEFER' && (
                          <div className="col-span-2">
                            <label className="block text-slate-400 mb-1">
                              Reefer Setpoint (°C)
                            </label>
                            <input
                              type="number"
                              step="0.5"
                              value={reeferSetpoint}
                              onChange={(e) => setReeferSetpoint(Number(e.target.value))}
                              className="w-full rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 font-mono text-white"
                            />
                          </div>
                        )}
                      </div>

                      <div className="flex gap-2 pt-1">
                        <button
                          type="button"
                          data-testid="recommend-slot-btn"
                          disabled={busy}
                          onClick={() => void handleRecommend()}
                          className="flex-1 rounded-lg border border-sky-500/40 bg-sky-500/15 py-2 text-xs font-semibold text-sky-200 hover:bg-sky-500/25 disabled:opacity-40"
                        >
                          Recommend Slot
                        </button>
                        <button
                          type="button"
                          data-testid="gate-in-btn"
                          disabled={busy || !canOperateCrane}
                          onClick={() => void handleGateIn()}
                          className="flex-1 inline-flex items-center justify-center gap-1.5 rounded-lg bg-sky-500 py-2 text-xs font-bold text-slate-950 hover:bg-sky-400 disabled:opacity-40"
                        >
                          {canOperateCrane ? (
                            <PlusCircle className="h-3.5 w-3.5" />
                          ) : (
                            <Lock className="h-3.5 w-3.5" />
                          )}
                          Gate-In Container
                        </button>
                      </div>
                    </div>
                  </div>
                </section>
              </>
            )}

            {activeTab === 'housekeeping' && (
              <HousekeepingPanel
                plan={housekeeping}
                role={user.role}
                busy={busy}
                onRefresh={() => void loadAllData()}
                onExecute={() => void handleExecuteHousekeeping()}
              />
            )}

            {activeTab === 'reefer' && (
              <ReeferMonitor
                reefers={activeReefers}
                readings={reeferReadings}
                role={user.role}
                busy={busy}
                onLogReading={handleLogReefer}
              />
            )}

            {activeTab === 'history' && (
              <HistoryAuditPanel
                movements={yard.movements}
                gatedOut={yard.gatedOutContainers}
                auditLogs={auditLogs}
                role={user.role}
                onDownloadManifest={() =>
                  void handleDownloadCsv('/v1/yard/manifest.csv', 'yardgrid-manifest.csv')
                }
                onDownloadMovements={() =>
                  void handleDownloadCsv('/v1/movements.csv', 'yardgrid-movements.csv')
                }
              />
            )}
          </>
        )}
      </main>
    </div>
  );
}
