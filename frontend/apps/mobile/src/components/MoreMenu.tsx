/**
 * MoreMenu — the overflow screen behind the bottom tab bar's "More" tab.
 *
 * Extracted verbatim from `App.tsx` (churn-hotspot refactor). The `MORE_ITEMS`
 * list is the per-screen churn magnet: every new secondary screen adds a row
 * here. Keeping it in a focused module means those additions no longer touch
 * the app shell. Behaviour is unchanged from the inline version.
 *
 * Row labels are localized through `t()` where a `labelKey` is given; a plain
 * `label` is a yet-to-be-localized English literal (see the person-months i18n
 * regression, #3474). Prefer `labelKey` for new rows.
 */

import { useTranslation } from 'react-i18next';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { colors } from '../screens/shared/screenStyles';

export interface MoreMenuProps {
  onNavigate: (screen: string) => void;
}

const MORE_ITEMS: ReadonlyArray<{
  icon: string;
  label?: string;
  labelKey?: string;
  screen: string;
}> = [
  { icon: '🔔', label: 'Notifications', screen: 'Notifications' },
  { icon: '💬', label: 'Messages', screen: 'Messages' },
  { icon: '🏘️', label: 'Neighbours', screen: 'Neighbors' },
  { icon: '📏', label: 'Meters', screen: 'Meters' },
  { icon: '👥', labelKey: 'personMonths.title', screen: 'PersonMonths' },
  { icon: '📷', labelKey: 'scanner.title', screen: 'Scanner' },
  { icon: '⚡', label: 'Outages', screen: 'Outages' },
  { icon: '📰', label: 'News', screen: 'News' },
  { icon: '📝', label: 'Forms', screen: 'Forms' },
  { icon: '🏢', label: 'Buildings', screen: 'Buildings' },
  { icon: '📑', label: 'Leases', screen: 'Leases' },
  { icon: '👤', label: 'Profile', screen: 'Profile' },
];

export function MoreMenu({ onNavigate }: MoreMenuProps) {
  const { t } = useTranslation();
  return (
    <View style={moreStyles.container}>
      <View style={moreStyles.header}>
        <Text style={moreStyles.title}>More</Text>
        <Text style={moreStyles.subtitle}>Everything else available in the app.</Text>
      </View>
      {MORE_ITEMS.map((item) => (
        <Pressable key={item.screen} style={moreStyles.row} onPress={() => onNavigate(item.screen)}>
          <Text style={moreStyles.rowIcon}>{item.icon}</Text>
          <Text style={moreStyles.rowLabel}>{item.labelKey ? t(item.labelKey) : item.label}</Text>
          <Text style={moreStyles.rowChevron}>›</Text>
        </Pressable>
      ))}
    </View>
  );
}

const moreStyles = StyleSheet.create({
  container: { flex: 1, backgroundColor: colors.surfaceMuted },
  header: {
    padding: 20,
    paddingTop: 60,
    backgroundColor: colors.white,
    borderBottomWidth: 1,
    borderBottomColor: colors.border,
  },
  title: { fontSize: 24, fontWeight: 'bold', color: colors.text },
  subtitle: { fontSize: 13, color: colors.textMuted, marginTop: 4 },
  row: {
    flexDirection: 'row',
    alignItems: 'center',
    paddingVertical: 16,
    paddingHorizontal: 20,
    backgroundColor: colors.white,
    borderBottomWidth: 1,
    borderBottomColor: colors.surfaceMuted,
  },
  rowIcon: { fontSize: 20, width: 32 },
  rowLabel: { flex: 1, fontSize: 16, color: colors.text },
  rowChevron: { fontSize: 20, color: colors.textSubtle },
});
