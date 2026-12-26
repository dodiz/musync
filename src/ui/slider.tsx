import { Slider as BaseSlider } from '@base-ui/react/slider';
import { cn } from '@/lib/utils.ts';

export interface SliderProps {
    value: number;
    min?: number;
    max?: number;
    step?: number;
    onValueChange: (value: number) => void;
    className?: string;
    'aria-label'?: string;
}

export function Slider({ value, min = 0, max = 1, step = 0.01, onValueChange, className, ...props }: SliderProps) {
    return (
        <BaseSlider.Root
            value={value}
            min={min}
            max={max}
            step={step}
            onValueChange={(val) => onValueChange(Array.isArray(val) ? val[0] : val)}
            className={cn('relative flex w-full touch-none select-none items-center', className)}
        >
            <BaseSlider.Control className="flex w-full cursor-pointer items-center py-2">
                <BaseSlider.Track className="relative h-1 w-full rounded-full bg-[var(--border)]">
                    <BaseSlider.Indicator className="h-full rounded-full bg-[var(--primary)]" />
                    <BaseSlider.Thumb
                        aria-label={props['aria-label']}
                        className="size-3 rounded-full bg-[var(--primary)] shadow-sm outline-none transition-transform hover:scale-110 focus-visible:ring-2 focus-visible:ring-[var(--primary)]/50"
                    />
                </BaseSlider.Track>
            </BaseSlider.Control>
        </BaseSlider.Root>
    );
}
