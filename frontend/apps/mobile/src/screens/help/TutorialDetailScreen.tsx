/**
 * Tutorial detail screen — renders one Help Center tutorial's steps.
 *
 * Epic 50 - Story 50.3: FAQ & Tutorials. The Help Center's tutorial list
 * navigated to `TutorialDetail`, but no such screen existed, so taps fell back
 * to the Dashboard. The tutorial copy (title, description, steps) already
 * lives in `HelpCenter` as `help.tutorials.<id>.*` i18n keys; this screen just
 * renders it.
 */
import { useTranslation } from 'react-i18next';
import { Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';

import { helpCenter } from '../../onboarding';
import { colors } from '../shared/screenStyles';

interface TutorialDetailScreenProps {
  tutorialId?: string;
  onBack: () => void;
}

export function TutorialDetailScreen({ tutorialId, onBack }: TutorialDetailScreenProps) {
  const { t } = useTranslation();
  const tutorial = tutorialId ? helpCenter.getTutorial(tutorialId) : undefined;

  return (
    <View style={styles.container}>
      <View style={styles.header}>
        <Pressable onPress={onBack} style={styles.backButton}>
          <Text style={styles.backButtonText}>← {t('common.back')}</Text>
        </Pressable>
        <Text style={styles.title}>{tutorial ? t(tutorial.title) : t('help.tutorialsTab')}</Text>
      </View>

      {tutorial ? (
        <ScrollView contentContainerStyle={styles.content}>
          <Text style={styles.description}>{t(tutorial.description)}</Text>
          {(tutorial.steps ?? []).map((step, index) => (
            <View key={step.id} style={styles.step}>
              <View style={styles.stepNumber}>
                <Text style={styles.stepNumberText}>{index + 1}</Text>
              </View>
              <View style={styles.stepBody}>
                <Text style={styles.stepTitle}>{t(step.title)}</Text>
                <Text style={styles.stepContent}>{t(step.content)}</Text>
              </View>
            </View>
          ))}
        </ScrollView>
      ) : (
        <View style={styles.empty}>
          <Text style={styles.emptyTitle}>{t('help.noTutorials')}</Text>
        </View>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  container: {
    flex: 1,
    backgroundColor: colors.background,
  },
  header: {
    backgroundColor: colors.surface,
    paddingTop: 60,
    paddingHorizontal: 16,
    paddingBottom: 16,
    borderBottomWidth: 1,
    borderBottomColor: colors.border,
  },
  backButton: {
    marginBottom: 8,
  },
  backButtonText: {
    color: colors.accent,
    fontSize: 16,
  },
  title: {
    fontSize: 24,
    fontWeight: 'bold',
    color: colors.text,
  },
  content: {
    padding: 16,
    gap: 12,
  },
  description: {
    fontSize: 16,
    color: colors.textSecondary,
  },
  step: {
    flexDirection: 'row',
    backgroundColor: colors.surface,
    borderRadius: 8,
    padding: 12,
    gap: 12,
  },
  stepNumber: {
    width: 28,
    height: 28,
    borderRadius: 14,
    backgroundColor: colors.accent,
    alignItems: 'center',
    justifyContent: 'center',
  },
  stepNumberText: {
    color: colors.surface,
    fontWeight: '600',
  },
  stepBody: {
    flex: 1,
    gap: 4,
  },
  stepTitle: {
    fontSize: 16,
    fontWeight: '600',
    color: colors.text,
  },
  stepContent: {
    fontSize: 14,
    color: colors.textSecondary,
  },
  empty: {
    alignItems: 'center',
    padding: 32,
  },
  emptyTitle: {
    fontSize: 16,
    color: colors.textMuted,
  },
});
