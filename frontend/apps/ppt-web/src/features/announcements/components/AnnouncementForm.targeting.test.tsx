/// <reference types="vitest/globals" />
/**
 * Announcement targeting (gap audit 2.6): the form must send the ids of the
 * selected target type only. Switching type used to keep the previous
 * selection, so a building id could be posted as a unit id or a role key.
 */
import { fireEvent, render, screen } from '@testing-library/react';
import { AnnouncementForm } from './AnnouncementForm';

const buildings = [{ id: 'b1', name: 'Hlavná 1' }];
const roles = [
  { id: 'owner', name: 'Owner' },
  { id: 'tenant', name: 'Tenant' },
];

function fillTitleAndContent() {
  fireEvent.change(screen.getByLabelText(/Title/), { target: { value: 'Water shutoff' } });
  fireEvent.change(screen.getByPlaceholderText(/content/i), { target: { value: 'Tomorrow 8-12' } });
}

it('sends only the role keys after switching from buildings to roles', () => {
  const onSubmit = vi.fn();
  const onTargetTypeChange = vi.fn();
  render(
    <AnnouncementForm
      buildings={buildings}
      roles={roles}
      onSubmit={onSubmit}
      onCancel={() => {}}
      onTargetTypeChange={onTargetTypeChange}
    />
  );
  fillTitleAndContent();

  fireEvent.click(screen.getByRole('button', { name: 'Building' }));
  fireEvent.click(screen.getByLabelText('Hlavná 1'));
  fireEvent.click(screen.getByRole('button', { name: 'By Role' }));
  fireEvent.click(screen.getByLabelText('Owner'));
  fireEvent.submit(
    screen.getByRole('button', { name: /Create/ }).closest('form') as HTMLFormElement
  );

  expect(onTargetTypeChange).toHaveBeenLastCalledWith('roles');
  expect(onSubmit).toHaveBeenCalledWith(
    expect.objectContaining({ targetType: 'roles', targetIds: ['owner'] })
  );
});

it('lists the buildings it is given', () => {
  render(<AnnouncementForm buildings={buildings} onSubmit={vi.fn()} onCancel={() => {}} />);
  fireEvent.click(screen.getByRole('button', { name: 'Building' }));
  expect(screen.getByLabelText('Hlavná 1')).toBeInTheDocument();
});

it('hides role targeting when no roles are offered', () => {
  render(<AnnouncementForm buildings={buildings} onSubmit={vi.fn()} onCancel={() => {}} />);
  expect(screen.queryByRole('button', { name: 'By Role' })).not.toBeInTheDocument();
});
