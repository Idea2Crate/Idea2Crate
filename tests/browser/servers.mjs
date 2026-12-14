import {spawn} from 'node:child_process';

export function testServers() {
  const servers = [];
  return {
    start(executable, args, options) {
      const app = spawn(executable, ['run', '--no-system-clipboard', ...args],
        {...options, stdio: ['ignore', 'pipe', 'pipe']});
      const closed = new Promise(resolve => app.once('close', resolve));
      servers.push({app, closed});
      let diagnostics = '';
      app.stderr.on('data', data => { diagnostics += data; });
      return new Promise((resolve, reject) => {
        let output = '';
        const timeout = setTimeout(() => reject(Error(`Server failed to start: ${diagnostics}`)), 60000);
        app.once('error', error => { clearTimeout(timeout); reject(error); });
        app.once('close', code => { clearTimeout(timeout); reject(Error(`Server exited (${code}): ${diagnostics}`)); });
        app.stdout.on('data', data => {
          output += data;
          const url = output.match(/^Serving HTTP on .* port \d+ \((http:\/\/[^)]+)\) \.\.\.$/m)?.[1];
          if (url) { clearTimeout(timeout); resolve(url); }
        });
      });
    },
    async close() {
      for (const {app} of servers) app.kill();
      await Promise.all(servers.map(({closed}) => closed));
    },
  };
}
