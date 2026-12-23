import config from '@payload-config'
import { REST_DELETE, REST_GET, REST_OPTIONS, REST_PATCH, REST_POST, REST_PUT } from '@payloadcms/next/routes'
import { sameOrigin } from '@/lib/same-origin'

type Handler = ReturnType<typeof REST_POST>
const guarded = (h: Handler): Handler => async (req, ctx) =>
  sameOrigin(req.headers) ? h(req, ctx) : Response.json({ errors: [{ message: 'This request did not come from Keystead.' }] }, { status: 403 })

export const GET = REST_GET(config); export const OPTIONS = REST_OPTIONS(config)
export const POST = guarded(REST_POST(config)); export const PATCH = guarded(REST_PATCH(config))
export const PUT = guarded(REST_PUT(config)); export const DELETE = guarded(REST_DELETE(config))
