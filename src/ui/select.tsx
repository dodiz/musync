import { Select as BaseSelect } from '@base-ui/react/select';
import { Check, ChevronDown } from 'lucide-react';
import { cn } from '@/lib/utils.ts';

export interface SelectOption {
  value: string;
  label: string;
}

export interface SelectProps {
  value: string;
  onValueChange: (value: string) => void;
  options: SelectOption[];
  placeholder?: string;
  className?: string;
  id?: string;
  'aria-label'?: string;
}

export function Select({ value, onValueChange, options, placeholder, className, id, ...props }: SelectProps) {
  const selectedLabel = options.find((o) => o.value === value)?.label ?? placeholder ?? value;
  return (
    <BaseSelect.Root
      value={value}
      onValueChange={(v) => {
        if (v !== null) onValueChange(String(v));
      }}
    >
      <BaseSelect.Trigger
        id={id}
        aria-label={props['aria-label']}
        className={cn(
          'inline-flex h-8.5 min-w-[140px] cursor-pointer items-center justify-between gap-2 rounded-app-sm border border-border bg-card px-3 text-body text-fg outline-none hover:bg-card-hover focus-visible:border-primary',
          className
        )}
      >
        <span className="truncate">{selectedLabel}</span>
        <BaseSelect.Icon className="text-muted shrink-0">
          <ChevronDown size={14} />
        </BaseSelect.Icon>
      </BaseSelect.Trigger>
      <BaseSelect.Portal>
        <BaseSelect.Positioner sideOffset={6} className="z-[100]">
          <BaseSelect.Popup className="max-h-72 min-w-[var(--anchor-width)] overflow-y-auto rounded-app-sm border border-border bg-bg-elevated p-1 shadow-2xl outline-none">
            {options.map((opt) => (
              <BaseSelect.Item
                key={opt.value}
                value={opt.value}
                className="flex cursor-pointer items-center justify-between gap-2 rounded-sm px-2.5 py-1.5 text-body text-fg outline-none data-[highlighted]:bg-card-hover data-[selected]:font-medium"
              >
                <BaseSelect.ItemText>{opt.label}</BaseSelect.ItemText>
                <BaseSelect.ItemIndicator>
                  <Check size={14} className="text-primary" />
                </BaseSelect.ItemIndicator>
              </BaseSelect.Item>
            ))}
          </BaseSelect.Popup>
        </BaseSelect.Positioner>
      </BaseSelect.Portal>
    </BaseSelect.Root>
  );
}
