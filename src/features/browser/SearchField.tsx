import type { Ref } from "react";
import { SearchIcon } from "../../components/Icons";
import { useT } from "../../i18n";

/** Recursive search in the current folder. Escape clears it. */
export function SearchField({
  value,
  onChange,
  ref,
}: {
  value: string;
  onChange: (value: string) => void;
  ref: Ref<HTMLInputElement>;
}) {
  const t = useT();
  return (
    <div className="search">
      <SearchIcon className="search-icon" />
      <input
        ref={ref}
        type="search"
        value={value}
        placeholder={t("search.placeholder")}
        aria-label={t("search.label")}
        spellCheck={false}
        autoCorrect="off"
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape" && value !== "") {
            e.preventDefault();
            onChange("");
          }
        }}
      />
    </div>
  );
}
