/**
 * NavButton — a single item in the app's bottom tab bar.
 *
 * Extracted verbatim from `App.tsx` (churn-hotspot refactor) so the bottom-nav
 * presentation lives in one focused module instead of bloating the app shell.
 * Pure presentational: all state (which tab is active, the sync badge node)
 * is passed in by the shell. Visual behaviour is unchanged from the inline
 * version; it additionally carries the button accessibility semantics the
 * rest of the app's interactive controls use (role + label + selected state).
 */

import type { ReactNode } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { colors } from '../screens/shared/screenStyles';

export interface NavButtonProps {
  icon: string;
  label: string;
  isActive: boolean;
  onPress: () => void;
  badge?: number;
  syncBadge?: ReactNode;
}

export function NavButton({ icon, label, isActive, onPress, badge, syncBadge }: NavButtonProps) {
  return (
    <Pressable
      style={styles.navButton}
      onPress={onPress}
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityState={{ selected: isActive }}
    >
      <View style={styles.navIconContainer}>
        <Text style={styles.navIcon}>{icon}</Text>
        {badge != null && badge > 0 && (
          <View style={styles.badge}>
            <Text style={styles.badgeText}>{badge > 99 ? '99+' : badge}</Text>
          </View>
        )}
        {syncBadge && <View style={styles.syncBadgeContainer}>{syncBadge}</View>}
      </View>
      <Text style={[styles.navLabel, isActive && styles.navLabelActive]}>{label}</Text>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  navButton: {
    flex: 1,
    alignItems: 'center',
    justifyContent: 'center',
    paddingVertical: 8,
  },
  navIconContainer: {
    position: 'relative',
  },
  navIcon: {
    fontSize: 24,
  },
  badge: {
    position: 'absolute',
    top: -4,
    right: -10,
    backgroundColor: colors.danger,
    borderRadius: 10,
    minWidth: 18,
    height: 18,
    alignItems: 'center',
    justifyContent: 'center',
    paddingHorizontal: 4,
  },
  badgeText: {
    color: colors.white,
    fontSize: 10,
    fontWeight: 'bold',
  },
  navLabel: {
    fontSize: 11,
    color: colors.textMuted,
    marginTop: 4,
  },
  navLabelActive: {
    color: colors.accent,
    fontWeight: '600',
  },
  syncBadgeContainer: {
    position: 'absolute',
    top: -4,
    right: -12,
  },
});
