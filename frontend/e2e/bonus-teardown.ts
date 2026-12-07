import { rmSync } from 'node:fs';
export default function teardown() {
  if (process.env.SAT_TEL_E2E_RECORDING_DIR)
    rmSync(process.env.SAT_TEL_E2E_RECORDING_DIR, { recursive: true, force: true });
}
