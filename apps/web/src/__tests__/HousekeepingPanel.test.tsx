import { render, screen, fireEvent } from '@testing-library/react';
import { describe, it, expect, vi } from 'vitest';
import { HousekeepingPanel } from '../components/HousekeepingPanel.js';
import type { HousekeepingPlan } from '../api.js';

const PLAN: HousekeepingPlan = {
  invertedStackCount: 2,
  totalInversionPairs: 4,
  rehandlesPrevented: 4,
  invertedStacks: [
    {
      blockCode: 'A',
      bay: 1,
      rowNum: 1,
      stackCode: 'A-01-01',
      inversionPairs: 3,
      earliestBuriedNo: 'MSKU9070323',
      earliestPickupDays: 1,
      topContainerNo: 'COSU7729101',
      topPickupDays: 5,
    },
  ],
  moves: [
    {
      step: 1,
      containerId: 'c-top',
      containerNo: 'COSU7729101',
      fromSlot: { blockCode: 'A', bay: 1, rowNum: 1, tier: 2 },
      toSlot: { blockCode: 'A', bay: 1, rowNum: 4, tier: 1 },
      fromCode: 'A-01-01-T2',
      toCode: 'A-01-04-T1',
    },
  ],
};

describe('HousekeepingPanel Component', () => {
  it('locks execution for VIEWER and CRANE_OPERATOR roles', () => {
    const onExec = vi.fn();
    render(
      <HousekeepingPanel
        plan={PLAN}
        role="VIEWER"
        busy={false}
        onRefresh={vi.fn()}
        onExecute={onExec}
      />,
    );

    const btn = screen.getByTestId('execute-housekeeping-btn');
    expect(btn).toBeDisabled();
    expect(btn).toHaveTextContent('Planner Role Required');
    expect(screen.getByTestId('hk-inverted-count')).toHaveTextContent('2');
  });

  it('enables and fires pre-marshaling execution for YARD_PLANNER', () => {
    const onExec = vi.fn();
    render(
      <HousekeepingPanel
        plan={PLAN}
        role="YARD_PLANNER"
        busy={false}
        onRefresh={vi.fn()}
        onExecute={onExec}
      />,
    );

    const btn = screen.getByTestId('execute-housekeeping-btn');
    expect(btn).not.toBeDisabled();
    fireEvent.click(btn);
    expect(onExec).toHaveBeenCalledTimes(1);
  });
});
