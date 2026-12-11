# orcyn.xyz

Landing page for Orcyn: a Next.js static export served by a Cloudflare Worker.

```bash
npm install
npm run dev                      # http://localhost:3000
npm run build && npx wrangler deploy
```

The waitlist form posts to `NEXT_PUBLIC_WAITLIST_ENDPOINT` (see `.env.example`).
