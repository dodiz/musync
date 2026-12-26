import { Tabs as BaseTabs } from '@base-ui/react/tabs';
import { cn } from '@/lib/utils.ts';

export const Tabs = BaseTabs.Root;

export function TabsList({ className, ...props }: BaseTabs.List.Props) {
    return (
        <BaseTabs.List
            className={cn('flex items-center gap-1 border-b border-[var(--border)] mb-4 overflow-x-auto', className)}
            {...props}
        />
    );
}

export function TabsTrigger({ className, ...props }: BaseTabs.Tab.Props) {
    return (
        <BaseTabs.Tab
            className={cn(
                'cursor-pointer whitespace-nowrap border-0 border-b-2 border-transparent bg-transparent px-3.5 py-2.5 text-[13px] font-medium text-[var(--muted)] transition-colors hover:text-[var(--fg)] data-[selected]:border-[var(--primary)] data-[selected]:text-[var(--fg)] outline-none',
                className
            )}
            {...props}
        />
    );
}

export function TabsContent({ className, ...props }: BaseTabs.Panel.Props) {
    return <BaseTabs.Panel className={cn('outline-none', className)} {...props} />;
}
