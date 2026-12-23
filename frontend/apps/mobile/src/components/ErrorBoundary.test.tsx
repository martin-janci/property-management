/**
 * ErrorBoundary — unit tests.
 *
 * Locks the top-level crash contract: a child that throws during render must
 * NOT take the app down (white screen). The boundary catches the render error
 * and shows the localized fallback, and its retry action re-mounts the
 * children.
 *
 * The global test setup (src/test/setup.ts) mocks react-i18next so `t` honours
 * an explicit `defaultValue` — hence the assertions on the English fallback
 * strings the boundary passes to `ErrorState`.
 */

import { fireEvent, render, screen } from '@testing-library/react-native';
import { Text } from 'react-native';
import { ErrorBoundary } from './ErrorBoundary';

function Boom(): never {
  throw new Error('kaboom');
}

describe('ErrorBoundary', () => {
  // The boundary logs the caught error via console.error; silence it so the
  // expected-crash output doesn't pollute the test run.
  let errorSpy: jest.SpyInstance;
  beforeEach(() => {
    errorSpy = jest.spyOn(console, 'error').mockImplementation(() => {});
  });
  afterEach(() => {
    errorSpy.mockRestore();
  });

  it('renders children when nothing throws', async () => {
    await render(
      <ErrorBoundary>
        <Text>healthy</Text>
      </ErrorBoundary>
    );

    expect(screen.getByText('healthy')).toBeTruthy();
  });

  it('renders the localized fallback instead of crashing when a child throws', async () => {
    // If the boundary did not catch, this render call would throw and fail the
    // test — the fact that it resolves is itself the "no white screen" guarantee.
    await render(
      <ErrorBoundary>
        <Boom />
      </ErrorBoundary>
    );

    expect(screen.getByText('Something went wrong')).toBeTruthy();
    expect(screen.getByText('Try again')).toBeTruthy();
  });

  it('re-mounts the children when the fallback retry is pressed', async () => {
    // Throw on the first mount, succeed on the second so the retry path is
    // observable.
    let shouldThrow = true;
    function Flaky() {
      if (shouldThrow) {
        throw new Error('kaboom');
      }
      return <Text>recovered</Text>;
    }

    await render(
      <ErrorBoundary>
        <Flaky />
      </ErrorBoundary>
    );

    // Fallback is showing.
    expect(screen.getByText('Something went wrong')).toBeTruthy();

    // Next mount won't throw; pressing retry clears the error and re-renders.
    shouldThrow = false;
    await fireEvent.press(screen.getByText('Try again'));

    expect(screen.getByText('recovered')).toBeTruthy();
    expect(screen.queryByText('Something went wrong')).toBeNull();
  });

  it('renders a caller-supplied fallback when provided', async () => {
    await render(
      <ErrorBoundary fallback={() => <Text>custom fallback</Text>}>
        <Boom />
      </ErrorBoundary>
    );

    expect(screen.getByText('custom fallback')).toBeTruthy();
    expect(screen.queryByText('Something went wrong')).toBeNull();
  });
});
