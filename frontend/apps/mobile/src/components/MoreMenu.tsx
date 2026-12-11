/**
 * MoreMenu — the overflow screen behind the bottom tab bar's "More" tab.
 *
 * Extracted verbatim from `App.tsx` (churn-hotspot refactor). The `MORE_ITEMS`
 * list is the per-screen churn magnet: every new secondary screen adds a row
 * here. Keeping it in a focused module means those additions no longer touch
 * the app shell. Behaviour is unchanged from the inline version.
 *
 * Every row label is localized through `t(labelKey)`; the header title and
 * subtitle are too (see the person-months i18n regression, #3474, and #4021).
 * `labelKey` is required on every row so the shape can't regress to an
 * un-localized English literal.
 */

import { useTranslation } from 'react-i18next';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { colors } from '../screens/shared/screenStyles';

export interface MoreMenuProps {
  onNavigate: (screen: string) => void;
}

const MORE_ITEMS: ReadonlyArray<{
  icon: string;
  labelKey: string;
  screen: string;
}> = [
  { icon: '🔔', labelKey: 'notifications.title', screen: 'Notifications' },
  { icon: '💬', labelKey: 'messages.title', screen: 'Messages' },
  { icon: '🏘️', labelKey: 'neighbors.title', screen: 'Neighbors' },
  { icon: '📏', labelKey: 'meters.title', screen: 'Meters' },
  { icon: '👥', labelKey: 'personMonths.title', screen: 'PersonMonths' },
  { icon: '📷', labelKey: 'scanner.title', screen: 'Scanner' },
  { icon: '⚡', labelKey: 'outages.title', screen: 'Outages' },
  { icon: '📰', labelKey: 'news.title', screen: 'News' },
  { icon: '📝', labelKey: 'forms.title', screen: 'Forms' },
  { icon: '🏢', labelKey: 'buildings.title', screen: 'Buildings' },
  { icon: '📑', labelKey: 'leases.title', screen: 'Leases' },
  { icon: '👤', labelKey: 'profile.title', screen: 'Profile' },
];

export function MoreMenu({ onNavigate }: MoreMenuProps) {
  const { t } = useTranslation();
  return (
    <View style={moreStyles.container}>
      <View style={moreStyles.header}>
        <Text style={moreStyles.title}>{t('more.title')}</Text>
        <Text style={moreStyles.subtitle}>{t('more.subtitle')}</Text>
      </View>
      {MORE_ITEMS.map((item) => (
        <Pressable key={item.screen} style={moreStyles.row} onPress={() => onNavigate(item.screen)}>
          <Text style={moreStyles.rowIcon}>{item.icon}</Text>
          <Text style={moreStyles.rowLabel}>{t(item.labelKey)}</Text>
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
