import { useCallback, useEffect, useState } from 'react';
import {
  ArrowRight,
  Box,
  Compass,
  DollarSign,
  LogOut,
  PlusCircle,
  RefreshCw,
  Truck,
} from 'lucide-react';
import {
  api,
  type ContainerRecord,
  type GateOutPlan,
  type SlotRecommendation,
  type YardSnapshot,
} from './api.js';
import { YardMapCanvas } from './components/YardMapCanvas.js';
import { BayElevationView } from './components/BayElevationView.js';

export function App() {
  const [yard, setYard] = useState<YardSnapshot | null>(null);
  const [selectedBay, setSelectedBay] = useState({ blockCode: 'A', bay: 1 });
  const [selectedContainer, setSelectedContainer] = useState<ContainerRecord | null>(null);
  const [gateOutPlan, setGateOutPlan] = useState<GateOutPlan | null>(null);
  const [recommendation, setRecommendation] = useState<SlotRecommendation | null>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  // Gate-in form state
  const [line, setLine] = useState('MAERSK');
  const [sizeFt, setSizeFt] = useState(40);
  const [cargoType, setCargoType] = useState<'DRY' | 'REEFER' | 'HAZMAT'>('DRY');
  const [weightTons, setWeightTons] = useState(21.5);
  const [pickupDays, setPickupDays] = useState(2);

  const loadYard = useCallback(async () => {
    try {
      const snap = await api.getYard();
      setYard(snap);
      setError(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Unable to reach Rust YardGrid API');
    }
  }, []);

  useEffect(() => {
    void loadYard();
  }, [loadYard]);

  const handleInspectContainer = async (c: ContainerRecord) => {
    setSelectedContainer(c);
    setGateOutPlan(null);
    try {
      const plan = await api.getGateOutPlan(c.id);
      setGateOutPlan(plan);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to compute rehandling plan');
    }
  };

  const handleRecommend = async () => {
    setBusy(true);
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
    try {
      const res = await api.gateIn({
        shippingLine: line,
        sizeFt,
        cargoType,
        weightTons,
        expectedPickupDays: pickupDays,
        preferredSlot: recommendation?.slot,
      });
      setNotice(`Gated-in ${res.container.containerNo} (ISO 6346 valid) at ${res.slotCode}`);
      setRecommendation(null);
      await loadYard();
      if (res.container.blockCode && res.container.bay) {
        setSelectedBay({ blockCode: res.container.blockCode, bay: res.container.bay });
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Gate-in failed');
    } finally {
      setBusy(false);
    }
  };

  const handleExecuteGateOut = async () => {
    if (!selectedContainer) return;
    setBusy(true);
    try {
      const res = await api.executeGateOut(selectedContainer.id);
      setNotice(
        `Executed ${res.shiftsExecuted} crane rehandling shift(s) & gated out ${selectedContainer.containerNo} · Billed $${res.billing.totalUsd.toFixed(2)}`,
      );
      setSelectedContainer(null);
      setGateOutPlan(null);
      await loadYard();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Gate-out failed');
    } finally {
      setBusy(false);
    }
  };

  const activeBlock = yard?.blocks.find((b) => b.code === selectedBay.blockCode);

  return (
    <div className="min-h-screen bg-[#060a12] text-slate-100">
      <header className="sticky top-0 z-30 border-b border-slate-800/90 bg-[#060a12]/90 backdrop-blur-md">
        <div className="mx-auto flex max-w-7xl flex-wrap items-center justify-between gap-3 px-5 py-3.5">
          <div className="flex items-center gap-3">
            <div className="flex h-8 w-8 items-center justify-center rounded-lg border border-amber-500/40 bg-amber-500/15 text-amber-400">
              <Box className="h-4 w-4" />
            </div>
            <div>
              <div className="flex items-center gap-2">
                <span className="font-semibold tracking-tight text-white">YardGrid</span>
                <span className="rounded bg-slate-800 px-1.5 py-0.5 font-mono text-[10px] text-amber-300">
                  Rust Axum + 2D Canvas YMS
                </span>
              </div>
              <p className="text-[11px] text-slate-400">
                Hai Phong ICD · Block–Bay–Row–Tier Map, Crane Rehandling &amp; DEM/DET Engine
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={() => void loadYard()}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs text-slate-200 hover:bg-slate-800"
          >
            <RefreshCw className="h-3.5 w-3.5" /> Refresh Yard
          </button>
        </div>
      </header>

      <main className="mx-auto max-w-7xl px-5 py-6 space-y-6">
        {error && (
          <div className="rounded-xl border border-rose-500/40 bg-rose-950/30 p-3.5 text-xs text-rose-200">
            {error}
          </div>
        )}
        {notice && (
          <div className="rounded-xl border border-emerald-500/40 bg-emerald-950/30 p-3.5 font-mono text-xs text-emerald-200">
            {notice}
          </div>
        )}

        {yard && (
          <>
            {/* KPI Strip */}
            <section className="grid grid-cols-2 lg:grid-cols-4 gap-4">
              <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
                <div className="text-xs text-slate-400">Containers In Yard</div>
                <div className="mt-1 font-mono text-2xl font-bold text-white">
                  {yard.kpi.inYardCount}{' '}
                  <span className="text-xs font-normal text-slate-400">
                    / {yard.kpi.totalCapacity} slots ({yard.kpi.occupancyPct}%)
                  </span>
                </div>
              </div>
              <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
                <div className="text-xs text-slate-400">Specialty Cargo</div>
                <div className="mt-1 font-mono text-xl font-bold text-sky-300">
                  {yard.kpi.reeferCount} Reefer ·{' '}
                  <span className="text-amber-300">{yard.kpi.hazmatCount} Hazmat</span>
                </div>
              </div>
              <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
                <div className="text-xs text-slate-400">Overdue Demurrage Stacks</div>
                <div className="mt-1 font-mono text-2xl font-bold text-rose-400">
                  {yard.kpi.overdueCount}
                </div>
              </div>
              <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
                <div className="text-xs text-slate-400">Billed DEM/DET Revenue</div>
                <div className="mt-1 font-mono text-2xl font-bold text-emerald-400">
                  ${yard.kpi.totalBilledUsd.toFixed(2)}
                </div>
              </div>
            </section>

            {/* Interactive Top-Down 2D Canvas Yard Map */}
            <section className="space-y-2">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <h2 className="flex items-center gap-2 text-sm font-semibold text-white">
                  <Compass className="h-4 w-4 text-emerald-400" />
                  Interactive 2D Yard Map (Click any Bay to inspect vertical Tier 1–4 stacks)
                </h2>
                <div className="flex items-center gap-3 text-[11px] text-slate-400">
                  <span className="flex items-center gap-1">
                    <span className="h-2.5 w-2.5 rounded-full bg-rose-500" /> Overdue Demurrage
                  </span>
                  <span className="flex items-center gap-1">
                    <span className="h-2.5 w-2.5 rounded-sm border border-emerald-400" /> Recommended Slot
                  </span>
                </div>
              </div>
              <YardMapCanvas
                blocks={yard.blocks}
                containers={yard.containers}
                selectedBay={selectedBay}
                recommendedSlot={recommendation?.slot ?? null}
                onSelectBay={(blockCode, bay) => setSelectedBay({ blockCode, bay })}
              />
            </section>

            {/* Bay Elevation + Rehandling / Gate-In Control Column */}
            <section className="grid grid-cols-1 lg:grid-cols-12 gap-5">
              <div className="lg:col-span-7 space-y-5">
                <BayElevationView
                  block={activeBlock}
                  bay={selectedBay.bay}
                  containers={yard.containers}
                  selectedContainerId={selectedContainer?.id ?? null}
                  onSelectContainer={(c) => void handleInspectContainer(c)}
                />

                {/* Recent Crane Movement Ledger */}
                <div className="rounded-xl border border-slate-800 bg-slate-900/60 overflow-hidden">
                  <div className="border-b border-slate-800 px-4 py-2.5 text-xs font-semibold uppercase tracking-wider text-slate-400">
                    RTG Crane &amp; Gate Movement Log
                  </div>
                  <div className="divide-y divide-slate-800/70 max-h-56 overflow-y-auto">
                    {yard.movements.slice(0, 12).map((mv) => (
                      <div
                        key={mv.id}
                        className="flex flex-wrap items-center justify-between gap-2 px-4 py-2 text-xs"
                      >
                        <div className="flex items-center gap-2">
                          <span
                            className={`rounded px-1.5 py-0.5 font-mono text-[10px] font-bold ${
                              mv.moveType === 'SHIFT'
                                ? 'bg-amber-500/20 text-amber-300'
                                : mv.moveType === 'GATE_OUT'
                                  ? 'bg-emerald-500/20 text-emerald-300'
                                  : 'bg-sky-500/20 text-sky-300'
                            }`}
                          >
                            {mv.moveType}
                          </span>
                          <span className="font-mono font-semibold text-white">
                            {mv.containerNo}
                          </span>
                          <span className="text-slate-400 truncate max-w-[260px]">{mv.notes}</span>
                        </div>
                        <span className="font-mono text-[10px] text-slate-500">
                          {mv.fromSlot ? `${mv.fromSlot} → ` : ''}
                          {mv.toSlot || 'OUT'}
                        </span>
                      </div>
                    ))}
                  </div>
                </div>
              </div>

              {/* Right: Gate-Out Rehandling Plan OR Smart Gate-In Optimizer */}
              <div className="lg:col-span-5 space-y-5">
                {gateOutPlan && (
                  <div className="rounded-xl border border-emerald-500/40 bg-slate-900/80 p-5 space-y-4">
                    <div className="flex items-center justify-between">
                      <div>
                        <span className="font-mono text-xs text-emerald-400">
                          CRANE REHANDLING &amp; DEM/DET PLAN
                        </span>
                        <h3 className="text-base font-bold text-white">
                          {gateOutPlan.targetContainer.containerNo} ({gateOutPlan.targetContainer.shippingLine})
                        </h3>
                      </div>
                      <span className="rounded bg-slate-800 px-2 py-1 font-mono text-xs text-amber-300">
                        {gateOutPlan.blockingCount} shift{gateOutPlan.blockingCount === 1 ? '' : 's'}
                      </span>
                    </div>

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
                        DEM/DET Invoice ({gateOutPlan.billing.dwellDays}d dwell · {gateOutPlan.billing.freeDays}d free)
                      </div>
                      {gateOutPlan.billing.lines.map((l, i) => (
                        <div key={i} className="flex justify-between text-[11px] text-slate-400">
                          <span>{l.label}</span>
                          <span className="font-mono text-slate-200">${l.subtotalUsd.toFixed(2)}</span>
                        </div>
                      ))}
                      <div className="flex justify-between border-t border-slate-800 pt-1.5 font-bold text-white">
                        <span>Total Gate-Out Charge</span>
                        <span className="font-mono text-emerald-400">
                          ${gateOutPlan.billing.totalUsd.toFixed(2)}
                        </span>
                      </div>
                    </div>

                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => void handleExecuteGateOut()}
                      className="w-full inline-flex items-center justify-center gap-2 rounded-lg bg-emerald-500 py-2.5 text-xs font-bold text-slate-950 hover:bg-emerald-400 disabled:opacity-50"
                    >
                      <LogOut className="h-4 w-4" />
                      Execute {gateOutPlan.shifts.length} Shift(s) &amp; Gate-Out Container
                    </button>
                  </div>
                )}

                {/* Smart Gate-In Panel */}
                <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-5 space-y-3.5">
                  <div className="flex items-center gap-2 text-sm font-semibold text-white">
                    <Truck className="h-4 w-4 text-sky-400" />
                    Smart Gate-In &amp; Rust EDT Slot Optimizer
                  </div>
                  <div className="grid grid-cols-2 gap-3 text-xs">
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
                  </div>

                  <div className="flex gap-2 pt-1">
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => void handleRecommend()}
                      className="flex-1 rounded-lg border border-sky-500/40 bg-sky-500/15 py-2 text-xs font-semibold text-sky-200 hover:bg-sky-500/25"
                    >
                      Recommend Optimal Slot
                    </button>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => void handleGateIn()}
                      className="flex-1 inline-flex items-center justify-center gap-1.5 rounded-lg bg-sky-500 py-2 text-xs font-bold text-slate-950 hover:bg-sky-400"
                    >
                      <PlusCircle className="h-3.5 w-3.5" /> Gate-In Container
                    </button>
                  </div>
                </div>
              </div>
            </section>
          </>
        )}
      </main>
    </div>
  );
}
