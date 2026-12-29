import { mkdir, rm, copyFile, writeFile, access } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(__dirname, '..');
const distDir = path.join(rootDir, 'dist');
const rawBase = 'https://raw.githubusercontent.com/ibreez3/orbit/bec6008';

const textFiles = [
  { src: 'index.html', dest: 'index.html' },
  { src: 'styles.css', dest: 'styles.css' },
  { src: 'app.js', dest: 'app.js' },
  { src: 'assets/hostwren.svg', dest: 'assets/hostwren.svg' }
];

const binaryAssets = [
  { local: 'assets/app-icon.png', dest: 'assets/app-icon.png', repoPath: 'app-icon.png' },
  { local: 'assets/screenshots/workspace-sftp.png', dest: 'assets/screenshots/workspace-sftp.png', repoPath: 'docs/screenshots/workspace-sftp.png' },
  { local: 'assets/screenshots/ai-agent.jpg', dest: 'assets/screenshots/ai-agent.jpg', repoPath: 'docs/screenshots/ai-agent.jpg' },
  { local: 'assets/screenshots/plugin-docker.jpg', dest: 'assets/screenshots/plugin-docker.jpg', repoPath: 'docs/screenshots/plugin-docker.jpg' },
  { local: 'assets/screenshots/sftp-tab.png', dest: 'assets/screenshots/sftp-tab.png', repoPath: 'docs/screenshots/sftp-tab.png' },
  { local: 'assets/screenshots/monitor-overview.png', dest: 'assets/screenshots/monitor-overview.png', repoPath: 'docs/screenshots/monitor-overview.png' },
  { local: 'assets/screenshots/monitor-ports.png', dest: 'assets/screenshots/monitor-ports.png', repoPath: 'docs/screenshots/monitor-ports.png' },
  { local: 'assets/screenshots/monitor-network.png', dest: 'assets/screenshots/monitor-network.png', repoPath: 'docs/screenshots/monitor-network.png' },
  { local: 'assets/screenshots/snippets-terminal.jpg', dest: 'assets/screenshots/snippets-terminal.jpg', repoPath: 'docs/screenshots/snippets-terminal.jpg' },
  { local: 'assets/screenshots/settings-themes.jpg', dest: 'assets/screenshots/settings-themes.jpg', repoPath: 'docs/screenshots/settings-themes.jpg' },
  { local: 'assets/screenshots/settings-highlights.jpg', dest: 'assets/screenshots/settings-highlights.jpg', repoPath: 'docs/screenshots/settings-highlights.jpg' }
];

async function fileExists(filePath) {
  try {
    await access(filePath);
    return true;
  } catch {
    return false;
  }
}

async function fetchWithRetry(url, attempts = 3) {
  let lastError;
  for (let i = 1; i <= attempts; i++) {
    try {
      const response = await fetch(url);
      if (!response.ok) {
        throw new Error(`HTTP ${response.status} ${response.statusText} for ${url}`);
      }
      const buffer = Buffer.from(await response.arrayBuffer());
      if (buffer.length === 0) {
        throw new Error(`Empty response body for ${url}`);
      }
      return buffer;
    } catch (err) {
      lastError = err;
      if (i < attempts) {
        await new Promise((r) => setTimeout(r, 500 * i));
      }
    }
  }
  throw lastError;
}

async function main() {
  await rm(distDir, { recursive: true, force: true });
  await mkdir(path.join(distDir, 'assets', 'screenshots'), { recursive: true });

  const built = [];

  for (const item of textFiles) {
    const srcPath = path.join(rootDir, item.src);
    const destPath = path.join(distDir, item.dest);
    await copyFile(srcPath, destPath);
    built.push({ file: item.dest, source: 'local' });
  }

  for (const asset of binaryAssets) {
    const localPath = path.join(rootDir, asset.local);
    const destPath = path.join(distDir, asset.dest);
    if (await fileExists(localPath)) {
      await copyFile(localPath, destPath);
      built.push({ file: asset.dest, source: 'local' });
    } else {
      const url = `${rawBase}/${asset.repoPath}`;
      const buf = await fetchWithRetry(url);
      await writeFile(destPath, buf);
      built.push({ file: asset.dest, source: 'github', bytes: buf.length });
    }
  }

  console.log(`Prepared ${built.length} files in ${distDir}`);
  for (const entry of built) {
    const sizeNote = entry.bytes ? ` (${entry.bytes} bytes)` : '';
    console.log(`- ${entry.file} [${entry.source}]${sizeNote}`);
  }
}

main().catch((err) => {
  console.error('Asset preparation failed:', err);
  process.exit(1);
});
