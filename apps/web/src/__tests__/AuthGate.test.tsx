import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { AuthGate } from '../components/AuthGate.js';
import { api } from '../api.js';

describe('AuthGate Component', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it('logs in via 1-click Yard Planner demo preset and invokes callback', async () => {
    const loginSpy = vi.spyOn(api, 'login').mockResolvedValue({
      token: 'jwt-test-token',
      user: {
        id: 'u-1',
        email: 'planner@haiphong-icd.vn',
        fullName: 'Nguyen Minh Tuan',
        role: 'YARD_PLANNER',
      },
    });
    const onAuth = vi.fn();

    render(<AuthGate onAuthenticated={onAuth} />);
    fireEvent.click(screen.getByTestId('demo-login-YARD_PLANNER'));

    await waitFor(() => {
      expect(loginSpy).toHaveBeenCalledWith('planner@haiphong-icd.vn', 'Planner@2026');
      expect(onAuth).toHaveBeenCalledWith(
        'jwt-test-token',
        expect.objectContaining({ role: 'YARD_PLANNER' }),
      );
    });
  });

  it('surfaces backend authentication errors cleanly', async () => {
    vi.spyOn(api, 'login').mockRejectedValue(new Error('Invalid email or password'));
    const onAuth = vi.fn();

    render(<AuthGate onAuthenticated={onAuth} />);
    fireEvent.click(screen.getByRole('button', { name: /Sign In to Hai Phong ICD Terminal/i }));

    await waitFor(() => {
      expect(screen.getByTestId('auth-error')).toHaveTextContent('Invalid email or password');
      expect(onAuth).not.toHaveBeenCalled();
    });
  });
});
