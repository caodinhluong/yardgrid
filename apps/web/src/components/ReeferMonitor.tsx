import { useEffect, useState } from 'react';
import { AlertTriangle, CheckCircle2, Lock, Snowflake, Thermometer } from 'lucide-react';
import type { ContainerRecord, ReeferReading, UserRole } from '../api.js';
import { roleAtLeast } from '../api.js';

interface Props {
  reefers: ContainerRecord[];
  readings: ReeferReading[];
  role: UserRole;
  busy: boolean;
  onLogReading: (containerId: string, tempC: number, powerOk: boolean) => Promise<void>;
}

export function ReeferMonitor({ reefers, readings, role, busy, onLogReading }: Props) {
  const canLog = roleAtLeast(role, 'CRANE_OPERATOR');
  const [selectedId, setSelectedId] = useState<string>(reefers[0]?.id ?? '');
  const [tempC, setTempC] = useState<string>('-18.0');
  const [powerOk, setPowerOk] = useState<boolean>(true);

  useEffect(() => {
    if (!selectedId && reefers.length > 0) {
      setSelectedId(reefers[0]!.id);
    }
  }, [reefers, selectedId]);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedId) return;
    const parsed = Number(tempC);
    if (Number.isNaN(parsed)) return;
    await onLogReading(selectedId, parsed, powerOk);
  };

  return (
    <div className="grid grid-cols-1 lg:grid-cols-12 gap-5">
      <div className="lg:col-span-7 space-y-4">
        <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-5 space-y-3">
          <div className="flex items-center justify-between">
            <h2 className="flex items-center gap-2 text-sm font-bold text-white">
              <Snowflake className="h-4 w-4 text-sky-400" />
              Plugged-In Reefer Inventory (Block B Cold Chain)
            </h2>
            <span className="font-mono text-xs text-slate-400">{reefers.length} plugged units</span>
          </div>

          <div className="space-y-2">
            {reefers.map((c) => {
              const sp = c.reeferSetpointC ?? -18.0;
              const act = c.lastTempC ?? sp;
              const delta = act - sp;
              return (
                <div
                  key={c.id}
                  data-testid={`reefer-row-${c.containerNo}`}
                  className={`rounded-lg border p-3 flex flex-wrap items-center justify-between gap-2 text-xs ${
                    c.tempAlert
                      ? 'border-rose-500/50 bg-rose-950/25'
                      : 'border-slate-800 bg-slate-950/60'
                  }`}
                >
                  <div>
                    <div className="flex items-center gap-2">
                      <span className="font-mono font-bold text-white">{c.containerNo}</span>
                      <span className="font-mono text-[10px] text-slate-400">
                        {c.blockCode}-{String(c.bay ?? 0).padStart(2, '0')}-
                        {String(c.rowNum ?? 0).padStart(2, '0')}-T{c.tier}
                      </span>
                      <span className="text-slate-400">{c.shippingLine}</span>
                    </div>
                    <div className="mt-1 font-mono text-[11px] text-slate-300">
                      Setpoint: <span className="text-sky-300">{sp.toFixed(1)}°C</span> · Actual:{' '}
                      <span className={c.tempAlert ? 'font-bold text-rose-300' : 'text-emerald-300'}>
                        {act.toFixed(1)}°C
                      </span>{' '}
                      ({delta >= 0 ? '+' : ''}
                      {delta.toFixed(1)}°C)
                    </div>
                  </div>
                  {c.tempAlert ? (
                    <span className="inline-flex items-center gap-1 rounded bg-rose-500/20 px-2 py-1 font-mono text-[10px] font-bold text-rose-300">
                      <AlertTriangle className="h-3 w-3" /> EXCURSION ALERT
                    </span>
                  ) : (
                    <span className="inline-flex items-center gap-1 rounded bg-emerald-500/20 px-2 py-1 font-mono text-[10px] font-bold text-emerald-300">
                      <CheckCircle2 className="h-3 w-3" /> NOMINAL
                    </span>
                  )}
                </div>
              );
            })}
          </div>
        </div>
      </div>

      <div className="lg:col-span-5 space-y-4">
        <form
          noValidate
          onSubmit={(e) => void handleSubmit(e)}
          className="rounded-xl border border-slate-800 bg-slate-900/60 p-5 space-y-3"
        >
          <div className="flex items-center gap-2 text-sm font-semibold text-white">
            <Thermometer className="h-4 w-4 text-sky-400" />
            Record Reefer Temperature Telemetry
          </div>
          <p className="text-xs text-slate-400">
            Excursion threshold: &gt;2.0°C drift = WARNING, &gt;4.0°C drift or power fault = CRITICAL alert across all connected consoles.
          </p>

          <div className="space-y-3 text-xs">
            <div>
              <label htmlFor="reefer-select" className="block text-slate-400 mb-1">
                Target Reefer Container
              </label>
              <select
                id="reefer-select"
                value={selectedId}
                onChange={(e) => setSelectedId(e.target.value)}
                className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-white"
              >
                {reefers.map((r) => (
                  <option key={r.id} value={r.id}>
                    {r.containerNo} (SP {(r.reeferSetpointC ?? -18).toFixed(1)}°C)
                  </option>
                ))}
              </select>
            </div>

            <div className="grid grid-cols-2 gap-3">
              <div>
                <label htmlFor="reefer-temp-input" className="block text-slate-400 mb-1">
                  Measured Temp (°C)
                </label>
                <input
                  id="reefer-temp-input"
                  data-testid="reefer-temp-input"
                  type="number"
                  step="any"
                  value={tempC}
                  onChange={(e) => setTempC(e.target.value)}
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-white"
                />
              </div>
              <div className="flex items-end pb-2">
                <label className="inline-flex items-center gap-2 text-slate-200 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={powerOk}
                    onChange={(e) => setPowerOk(e.target.checked)}
                    className="rounded border-slate-700"
                  />
                  Shore Power OK
                </label>
              </div>
            </div>
          </div>

          <button
            type="submit"
            data-testid="submit-reefer-log-btn"
            disabled={busy || !canLog || !selectedId}
            className="w-full inline-flex items-center justify-center gap-1.5 rounded-lg bg-sky-500 py-2.5 text-xs font-bold text-slate-950 hover:bg-sky-400 disabled:opacity-40"
          >
            {!canLog && <Lock className="h-3.5 w-3.5" />}
            {canLog ? 'Log Temperature Reading' : 'Crane Operator Role Required'}
          </button>
        </form>

        <div className="rounded-xl border border-slate-800 bg-slate-900/60 overflow-hidden">
          <div className="border-b border-slate-800 px-4 py-2.5 text-xs font-semibold uppercase tracking-wider text-slate-400">
            Recent Telemetry Readings
          </div>
          <div className="divide-y divide-slate-800/70 max-h-64 overflow-y-auto">
            {readings.slice(0, 15).map((r) => (
              <div key={r.id} className="flex items-center justify-between px-4 py-2 text-xs">
                <div>
                  <span className="font-mono font-semibold text-white">{r.containerNo}</span>
                  <span className="ml-2 font-mono text-slate-300">
                    {r.tempC.toFixed(1)}°C / SP {r.setpointC.toFixed(1)}°C
                  </span>
                </div>
                <span
                  className={`rounded px-1.5 py-0.5 font-mono text-[10px] font-bold ${
                    r.severity === 'CRITICAL'
                      ? 'bg-rose-500/25 text-rose-300'
                      : r.severity === 'WARNING'
                        ? 'bg-amber-500/25 text-amber-300'
                        : 'bg-emerald-500/20 text-emerald-300'
                  }`}
                >
                  {r.severity}
                </span>
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}
