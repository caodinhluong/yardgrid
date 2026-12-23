import { Flame, Lock, Snowflake, Thermometer } from 'lucide-react';
import type { ContainerRecord, YardBlock } from '../api.js';

interface Props {
  block: YardBlock | undefined;
  bay: number;
  containers: ContainerRecord[];
  selectedContainerId: string | null;
  highlightedIds?: Set<string>;
  onSelectContainer: (c: ContainerRecord) => void;
}

const LINE_COLORS: Record<string, string> = {
  MAERSK: 'border-sky-500/60 bg-sky-950/60',
  MSC: 'border-amber-500/60 bg-amber-950/50',
  'CMA CGM': 'border-indigo-500/60 bg-indigo-950/60',
  COSCO: 'border-cyan-500/60 bg-cyan-950/60',
  ONE: 'border-pink-500/60 bg-pink-950/50',
  EVERGREEN: 'border-emerald-500/60 bg-emerald-950/50',
  'HAPAG-LLOYD': 'border-orange-500/60 bg-orange-950/50',
};

/**
 * Interactive RTG Crane Bay Cross-Section View (Rows x Tiers 4 down to 1).
 * Surfaces Customs Hold locks, Reefer Excursion telemetry alerts, and top-of-stack markers.
 */
export function BayElevationView({
  block,
  bay,
  containers,
  selectedContainerId,
  highlightedIds,
  onSelectContainer,
}: Props) {
  if (!block) return null;

  const tiers = Array.from({ length: block.maxTiers }, (_, i) => block.maxTiers - i);
  const rows = Array.from({ length: block.rows }, (_, i) => i + 1);

  const lookup = new Map<string, ContainerRecord>();
  const topTierByRow = new Map<number, number>();
  for (const c of containers) {
    if (c.blockCode === block.code && c.bay === bay && c.rowNum && c.tier) {
      lookup.set(`${c.rowNum}:${c.tier}`, c);
      const curTop = topTierByRow.get(c.rowNum) ?? 0;
      if (c.tier > curTop) topTierByRow.set(c.rowNum, c.tier);
    }
  }

  return (
    <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-5 space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h3 className="text-sm font-semibold text-white">
            Bay Cross-Section Elevation — Block {block.code} · Bay {String(bay).padStart(2, '0')}
          </h3>
          <p className="text-xs text-slate-400">
            Click any container to inspect RTG rehandling moves, Customs Hold status, manual relocate &amp; DEM/DET fees
          </p>
        </div>
        <span className="font-mono text-xs text-emerald-400">
          RTG Span: {block.rows} Rows × {block.maxTiers} Tiers
        </span>
      </div>

      <div className="overflow-x-auto">
        <div className="min-w-[540px] space-y-2">
          {tiers.map((tier) => (
            <div key={tier} className="grid grid-cols-[54px_repeat(4,1fr)] gap-2 items-stretch">
              <div className="flex items-center justify-center rounded-lg bg-slate-950 font-mono text-xs font-bold text-slate-400 border border-slate-800">
                T{tier}
              </div>
              {rows.map((row) => {
                const c = lookup.get(`${row}:${tier}`);
                if (!c) {
                  return (
                    <div
                      key={`${row}-${tier}`}
                      className="h-[72px] rounded-lg border border-dashed border-slate-800/80 bg-slate-950/40 flex items-center justify-center font-mono text-[10px] text-slate-600"
                    >
                      R{row}·T{tier}
                    </div>
                  );
                }

                const dwellDays = Math.max(
                  1,
                  Math.floor((Date.now() - new Date(c.gateInAt).getTime()) / 86_400_000),
                );
                const overdue = dwellDays > (c.cargoType === 'DRY' ? 5 : 3);
                const selected = c.id === selectedContainerId;
                const highlighted = highlightedIds?.has(c.id) ?? false;
                const isTop = topTierByRow.get(row) === tier;

                return (
                  <button
                    key={c.id}
                    type="button"
                    data-testid={`slot-${c.containerNo}`}
                    onClick={() => onSelectContainer(c)}
                    className={`h-[72px] rounded-lg border px-2.5 py-1.5 text-left transition-all flex flex-col justify-between ${
                      LINE_COLORS[c.shippingLine] || 'border-slate-700 bg-slate-800/80'
                    } ${
                      selected
                        ? 'ring-2 ring-emerald-400 scale-[1.02]'
                        : highlighted
                          ? 'ring-2 ring-yellow-400'
                          : 'hover:brightness-110'
                    }`}
                  >
                    <div className="flex items-center justify-between gap-1">
                      <span className="font-mono text-[11px] font-bold text-white truncate">
                        {c.containerNo}
                      </span>
                      <div className="flex items-center gap-1 shrink-0">
                        {c.onHold && (
                          <span
                            title={c.holdReason || 'Customs Hold'}
                            className="inline-flex items-center rounded bg-amber-500/25 px-1 py-0.5 text-[9px] font-bold text-amber-300"
                          >
                            <Lock className="h-2.5 w-2.5 mr-0.5" /> HOLD
                          </span>
                        )}
                        {c.cargoType === 'REEFER' && <Snowflake className="h-3 w-3 text-sky-300" />}
                        {c.cargoType === 'HAZMAT' && <Flame className="h-3 w-3 text-amber-300" />}
                      </div>
                    </div>

                    <div className="flex items-center justify-between font-mono text-[10px] text-slate-300">
                      <span>
                        {c.sizeFt}ft · {c.weightTons.toFixed(1)}t · EDT {c.expectedPickupDays}d
                      </span>
                      <span className={overdue ? 'font-bold text-rose-300' : 'text-slate-400'}>
                        {dwellDays}d
                      </span>
                    </div>

                    <div className="flex items-center justify-between font-mono text-[9px]">
                      {c.cargoType === 'REEFER' && c.lastTempC !== null ? (
                        <span
                          className={`inline-flex items-center gap-0.5 ${
                            c.tempAlert ? 'font-bold text-rose-300' : 'text-sky-300'
                          }`}
                        >
                          <Thermometer className="h-2.5 w-2.5" />
                          {c.lastTempC.toFixed(1)}°C {c.tempAlert ? 'ALERT' : ''}
                        </span>
                      ) : (
                        <span className="text-slate-500">{c.shippingLine}</span>
                      )}
                      {isTop && <span className="text-emerald-400/90">TOP</span>}
                    </div>
                  </button>
                );
              })}
            </div>
          ))}
          <div className="grid grid-cols-[54px_repeat(4,1fr)] gap-2 pt-1 font-mono text-[11px] text-center text-slate-500">
            <div />
            {rows.map((r) => (
              <div key={`lbl-${r}`}>Row {r}</div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}
