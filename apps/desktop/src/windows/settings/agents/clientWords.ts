import { useI18n } from "../../../i18n";

/** Why a word from the backend is shown: the `clients.` key when the three
 * catalogs have it, the raw word itself otherwise. Backend reasons are
 * sometimes a catalog word and sometimes a whole sentence; both are shown
 * as they are, never paraphrased. */
export function useWord() {
  const { t } = useI18n();
  return (prefix: string, word?: string | null): string | undefined => {
    if (!word) return undefined;
    const key = `${prefix}${word}`;
    return t(key) === key ? word : t(key);
  };
}
