import { useEffect, useRef } from 'react';
import type { ContainerRecord, YardBlock, YardSlot } from '../api.js';

interface Props {
  blocks: YardBlock[];
  containers: ContainerRecord[];
  selectedBay: { blockCode: string; bay: number };
  recommendedSlot: YardSlot | null;
  highlightedIds?: Set<string>;
  onSelectBay: (blockCode: string, bay: number) => void;
}

interface HitBox {
  x: number;
  y: number;
  w: number;
  h: number;
  blockCode: string;
  bay: number;
}

const CELL_W = 58;
const CELL_H = 38;
const CELL_GAP = 6;
const BLOCK_GAP = 26;

/**
 * High-DPI HTML5 2D Canvas Top-Down Container Yard Map (v2.0).
 * Renders Blocks A/B/C x Bays x Rows with stack-height heat shading, overdue demurrage dots,
 * Customs Hold badges, Reefer Excursion alerts, search highlight rings, and interactive Bay selection.
 */
export function YardMapCanvas({
  blocks,
  containers,
  selectedBay,
  recommendedSlot,
  highlightedIds,
  onSelectBay,
}: Props) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const hitBoxesRef = useRef<HitBox[]>([]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || blocks.length === 0) return;

    const dpr = window.devicePixelRatio || 1;
    const maxRows = Math.max(...blocks.map((b) => b.rows), 4);
    const totalW =
      blocks.reduce((acc, b) => acc + b.bays * (CELL_W + CELL_GAP) + 28, 0) +
      (blocks.length - 1) * BLOCK_GAP +
      24;
    const totalH = maxRows * (CELL_H + CELL_GAP) + 92;

    canvas.width = totalW * dpr;
    canvas.height = totalH * dpr;
    canvas.style.width = `${totalW}px`;
    canvas.style.height = `${totalH}px`;

    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.scale(dpr, dpr);

    // Background tarmac
    ctx.fillStyle = '#090f1d';
    ctx.fillRect(0, 0, totalW, totalH);

    // Group containers by (block, bay, row)
    const stackMap = new Map<string, ContainerRecord[]>();
    for (const c of containers) {
      if (!c.blockCode || !c.bay || !c.rowNum) continue;
      const key = `${c.blockCode}:${c.bay}:${c.rowNum}`;
      const arr = stackMap.get(key) || [];
      arr.push(c);
      stackMap.set(key, arr);
    }

    const hitBoxes: HitBox[] = [];
    let cursorX = 16;

    for (const block of blocks) {
      const bw = block.bays * (CELL_W + CELL_GAP) + 20;
      const bh = block.rows * (CELL_H + CELL_GAP) + 64;

      // Block container frame
      ctx.fillStyle = '#0f172a';
      ctx.strokeStyle = block.hasReeferPlugs
        ? '#0284c7'
        : block.allowHazmat
          ? '#d97706'
          : '#1e293b';
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.roundRect(cursorX, 12, bw, bh, 12);
      ctx.fill();
      ctx.stroke();

      // Block header text
      ctx.fillStyle = '#f8fafc';
      ctx.font = '700 12px Inter, sans-serif';
      ctx.fillText(block.name, cursorX + 12, 32);

      ctx.fillStyle = block.hasReeferPlugs ? '#38bdf8' : block.allowHazmat ? '#fbbf24' : '#94a3b8';
      ctx.font = '600 10px monospace';
      const tag = block.hasReeferPlugs ? 'REEFER PLUGS' : block.allowHazmat ? 'IMO HAZMAT' : 'DRY GENERAL';
      ctx.fillText(`${tag} · max T${block.maxTiers}`, cursorX + 12, 47);

      // Draw Bay columns x Row slots
      for (let bay = 1; bay <= block.bays; bay++) {
        const colX = cursorX + 12 + (bay - 1) * (CELL_W + CELL_GAP);
        const isSelectedBay = selectedBay.blockCode === block.code && selectedBay.bay === bay;

        if (isSelectedBay) {
          ctx.fillStyle = 'rgba(16, 185, 129, 0.08)';
          ctx.strokeStyle = 'rgba(16, 185, 129, 0.55)';
          ctx.lineWidth = 1.5;
          ctx.beginPath();
          ctx.roundRect(colX - 3, 56, CELL_W + 6, block.rows * (CELL_H + CELL_GAP) + 18, 8);
          ctx.fill();
          ctx.stroke();
        }

        ctx.fillStyle = isSelectedBay ? '#34d399' : '#64748b';
        ctx.font = '600 10px monospace';
        ctx.fillText(`BAY ${String(bay).padStart(2, '0')}`, colX + 10, 68);

        for (let row = 1; row <= block.rows; row++) {
          const cellY = 74 + (row - 1) * (CELL_H + CELL_GAP);
          const stack = stackMap.get(`${block.code}:${bay}:${row}`) || [];
          const height = stack.length;

          hitBoxes.push({ x: colX, y: cellY, w: CELL_W, h: CELL_H, blockCode: block.code, bay });

          const fillByHeight = [
            '#111827', // 0
            '#1e3a5f', // 1
            '#0f4c5c', // 2
            '#0d6e6e', // 3
            '#065f46', // 4 (full stack)
          ];
          const isRecommended =
            recommendedSlot &&
            recommendedSlot.blockCode === block.code &&
            recommendedSlot.bay === bay &&
            recommendedSlot.rowNum === row;
          const isHighlighted =
            highlightedIds && highlightedIds.size > 0 && stack.some((c) => highlightedIds.has(c.id));

          ctx.fillStyle = fillByHeight[Math.min(height, 4)]!;
          ctx.strokeStyle = isHighlighted
            ? '#facc15'
            : isRecommended
              ? '#34d399'
              : '#334155';
          ctx.lineWidth = isHighlighted || isRecommended ? 2.4 : 1;

          ctx.beginPath();
          ctx.roundRect(colX, cellY, CELL_W, CELL_H, 6);
          ctx.fill();
          ctx.stroke();

          if (height > 0) {
            const top = stack[stack.length - 1]!;
            ctx.fillStyle = '#f8fafc';
            ctx.font = '700 11px monospace';
            ctx.fillText(`T${height}/${block.maxTiers}`, colX + 7, cellY + 16);

            ctx.fillStyle = '#cbd5e1';
            ctx.font = '500 9.5px monospace';
            ctx.fillText(`${top.sizeFt}ft`, colX + 7, cellY + 30);

            // Overdue demurrage dot (top-right)
            const hasOverdue = stack.some((c) => {
              const dwell = (Date.now() - new Date(c.gateInAt).getTime()) / 86_400_000;
              return dwell > (c.cargoType === 'DRY' ? 5 : 3);
            });
            if (hasOverdue) {
              ctx.fillStyle = '#f43f5e';
              ctx.beginPath();
              ctx.arc(colX + CELL_W - 8, cellY + 9, 3.8, 0, Math.PI * 2);
              ctx.fill();
            }

            // Customs Hold amber badge (bottom-right)
            const hasHold = stack.some((c) => c.onHold);
            if (hasHold) {
              ctx.fillStyle = '#f59e0b';
              ctx.fillRect(colX + CELL_W - 14, cellY + CELL_H - 12, 9, 7);
            }

            // Reefer thermal excursion alert indicator (middle-right cyan/pink ring)
            const hasTempAlert = stack.some((c) => c.tempAlert);
            if (hasTempAlert) {
              ctx.fillStyle = '#38bdf8';
              ctx.strokeStyle = '#f43f5e';
              ctx.lineWidth = 1.5;
              ctx.beginPath();
              ctx.arc(colX + CELL_W - 8, cellY + 21, 3.8, 0, Math.PI * 2);
              ctx.fill();
              ctx.stroke();
            }
          } else {
            ctx.fillStyle = '#475569';
            ctx.font = '500 9.5px monospace';
            ctx.fillText(`R${row}`, colX + 21, cellY + 22);
          }
        }
      }

      cursorX += bw + BLOCK_GAP;
    }

    hitBoxesRef.current = hitBoxes;
  }, [blocks, containers, selectedBay, recommendedSlot, highlightedIds]);

  const handleClick = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const y = e.clientY - rect.top;
    const hit = hitBoxesRef.current.find(
      (b) => x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h,
    );
    if (hit) {
      onSelectBay(hit.blockCode, hit.bay);
    }
  };

  return (
    <div className="overflow-x-auto rounded-xl border border-slate-800 bg-[#090f1d] p-3">
      <canvas
        ref={canvasRef}
        data-testid="yard-map-canvas"
        onClick={handleClick}
        className="cursor-pointer block"
      />
    </div>
  );
}
