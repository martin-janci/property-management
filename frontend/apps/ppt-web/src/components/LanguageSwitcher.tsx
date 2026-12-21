import { useTranslation } from 'react-i18next';
import { type Locale, localeFlags, localeNames, locales } from '../i18n';
import { logError } from '../lib/logger';
import './LanguageSwitcher.css';

export function LanguageSwitcher() {
  const { t, i18n } = useTranslation();
  const currentLocale = i18n.language as Locale;

  const handleChange = (event: React.ChangeEvent<HTMLSelectElement>) => {
    const newLocale = event.target.value as Locale;
    void i18n.changeLanguage(newLocale).catch((error: unknown) => {
      logError('Failed to change language:', error);
    });
  };

  return (
    <select
      value={currentLocale}
      onChange={handleChange}
      className="language-switcher"
      aria-label={t('aria.selectLanguage')}
    >
      {locales.map((locale) => (
        <option key={locale} value={locale}>
          {localeFlags[locale]} {localeNames[locale]}
        </option>
      ))}
    </select>
  );
}
