/**
 * TutorialDetailScreen — renders a Help Center tutorial's steps (gap round 36).
 *
 * The Help Center navigated to `TutorialDetail` but no such screen existed.
 * The global react-i18next mock returns the key verbatim, so the screen
 * renders the `help.tutorials.<id>.*` keys that `HelpCenter` stores.
 */

import { fireEvent, render, screen } from '@testing-library/react-native';
import { TutorialDetailScreen } from './TutorialDetailScreen';

describe('TutorialDetailScreen', () => {
  it('renders the tutorial title, description and every step', async () => {
    await render(<TutorialDetailScreen tutorialId="tutorial-voting" onBack={jest.fn()} />);

    expect(screen.getByText('help.tutorials.tutorial-voting.title')).toBeTruthy();
    expect(screen.getByText('help.tutorials.tutorial-voting.description')).toBeTruthy();
    for (const step of ['step-1', 'step-2', 'step-3']) {
      expect(screen.getByText(`help.tutorials.tutorial-voting.steps.${step}.title`)).toBeTruthy();
      expect(screen.getByText(`help.tutorials.tutorial-voting.steps.${step}.content`)).toBeTruthy();
    }
  });

  it('shows the empty state for an unknown tutorial id', async () => {
    await render(<TutorialDetailScreen tutorialId="nope" onBack={jest.fn()} />);
    expect(screen.getByText('help.noTutorials')).toBeTruthy();
  });

  it('calls onBack from the back button', async () => {
    const onBack = jest.fn();
    await render(<TutorialDetailScreen tutorialId="tutorial-voting" onBack={onBack} />);
    await fireEvent.press(screen.getByText(/common\.back/));
    expect(onBack).toHaveBeenCalledTimes(1);
  });
});
