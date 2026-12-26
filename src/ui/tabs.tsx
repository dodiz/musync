import { Tabs as BaseTabs } from '@base-ui/react/tabs';
import { cn } from '@/lib/utils.ts';

export const Tabs = BaseTabs.Root;

export function TabsList({ className, ...props }: BaseTabs.List.Props) {
  return (
    <BaseTabs.List
      className={cn('flex items-center gap-1 border-b border-border mb-4 overflow-x-auto', className)}
      {...props}
    />
  );
}

export function TabsTrigger({ className, ...props }: BaseTabs.Tab.Props) {
  return (
    <BaseTabs.Tab
      className={cn(
        'cursor-pointer whitespace-nowrap border-0 border-b-2 border-transparent bg-transparent px-3.5 py-2.5 text-body font-medium text-muted transition-colors hover:text-fg data-[selected]:border-primary data-[selected]:text-fg outline-none',
        className
      )}
      {...props}
    />
  );
}

export function TabsContent({ className, ...props }: BaseTabs.Panel.Props) {
  return <BaseTabs.Panel className={cn('outline-none', className)} {...props} />;
}
