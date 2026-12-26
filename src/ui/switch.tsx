import { Switch as BaseSwitch } from '@base-ui/react/switch';
import { cn } from '@/lib/utils.ts';

export interface SwitchProps {
    checked: boolean;
    onCheckedChange: (checked: boolean) => void;
    disabled?: boolean;
    id?: string;
    className?: string;
    'aria-label'?: string;
}

export function Switch({ checked, onCheckedChange, disabled, id, className, ...props }: SwitchProps) {
    return (
        <BaseSwitch.Root
            id={id}
            checked={checked}
            onCheckedChange={onCheckedChange}
            disabled={disabled}
            aria-label={props['aria-label']}
            className={cn(
                'relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full border border-[var(--border)] bg-[var(--card)] transition-colors duration-150 data-[checked]:border-[var(--primary)] data-[checked]:bg-[var(--primary)] disabled:cursor-not-allowed disabled:opacity-50',
                className
            )}
        >
            <BaseSwitch.Thumb className="pointer-events-none block size-3.5 translate-x-0.5 rounded-full bg-[var(--fg)] shadow-sm transition-transform duration-150 data-[checked]:translate-x-[17px] data-[checked]:bg-[var(--primary-fg)]" />
        </BaseSwitch.Root>
    );
}
