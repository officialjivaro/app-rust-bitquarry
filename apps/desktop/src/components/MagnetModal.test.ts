import { fireEvent, render, screen } from '@testing-library/svelte';
import { vi } from 'vitest';

import MagnetModal from './MagnetModal.svelte';

function renderModal(onSubmit = vi.fn(async () => undefined)) {
  render(MagnetModal, {
    open: true,
    defaultDestination: 'C:\\Downloads',
    busy: false,
    onClose: vi.fn(),
    onSubmit,
    onChooseFolder: vi.fn(async () => 'D:\\Torrents')
  });
  return onSubmit;
}

test('rejects text that is not a v1 magnet URI', async () => {
  const onSubmit = renderModal();
  await fireEvent.input(screen.getByLabelText('Magnet URI'), { target: { value: 'not a magnet' } });
  await fireEvent.click(screen.getByRole('button', { name: 'Add magnet' }));
  expect(screen.getByText('Enter a BitTorrent v1 magnet link.')).toBeInTheDocument();
  expect(onSubmit).not.toHaveBeenCalled();
});
test('submits a valid magnet and destination', async () => {
  const onSubmit = renderModal();
  const uri = 'magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Test';
  await fireEvent.input(screen.getByLabelText('Magnet URI'), { target: { value: uri } });
  await fireEvent.click(screen.getByRole('button', { name: 'Add magnet' }));
  expect(onSubmit).toHaveBeenCalledWith({ magnetUri: uri, destination: 'C:\\Downloads' });
});

test('uses the folder returned by the native chooser', async () => {
  const onSubmit = renderModal();
  const uri = 'magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567';
  await fireEvent.input(screen.getByLabelText('Magnet URI'), { target: { value: uri } });
  await fireEvent.click(screen.getByRole('button', { name: 'Browse' }));
  await fireEvent.click(screen.getByRole('button', { name: 'Add magnet' }));
  expect(onSubmit).toHaveBeenCalledWith({ magnetUri: uri, destination: 'D:\\Torrents' });
});
