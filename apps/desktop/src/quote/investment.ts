import type {
  Battery_Serialize,
  Economics_Serialize,
  QuoteInvestment_Serialize,
} from '../bindings';
import { runCommand } from '../commands/runCommand';

/** The commands that put the quote's price in the economic study. */
export function investmentCommands(
  split: QuoteInvestment_Serialize,
  economics: Economics_Serialize,
  battery: Battery_Serialize | null,
  includeVat: boolean,
) {
  const k = includeVat ? 1 + split.vatPct / 100 : 1;
  const chf = (v: number) => Math.round(v * k);
  const commands: (
    | { type: 'SetEconomics'; economics: Economics_Serialize }
    | { type: 'SetBattery'; battery: Battery_Serialize }
  )[] = [{ type: 'SetEconomics', economics: { ...economics, investmentChf: chf(split.pvChf) } }];
  // The battery's price goes on the battery: the study adds it to the investment.
  if (battery && split.batteryChf != null)
    commands.push({ type: 'SetBattery', battery: { ...battery, priceChf: chf(split.batteryChf) } });
  return commands;
}

/** Applies the quote's price as investment (and battery price), as one undoable step. */
export async function applyQuoteInvestment(
  split: QuoteInvestment_Serialize,
  economics: Economics_Serialize,
  battery: Battery_Serialize | null,
  includeVat: boolean,
): Promise<boolean> {
  const commands = investmentCommands(split, economics, battery, includeVat);
  return (await runCommand('apply', { type: 'Batch', commands })) !== null;
}
