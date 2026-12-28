import { MigrateUpArgs, MigrateDownArgs, sql } from '@payloadcms/db-postgres'

export async function up({ db, payload, req }: MigrateUpArgs): Promise<void> {
  await db.execute(sql`
   CREATE TYPE "payload"."enum_website_steps_scene" AS ENUM('deal', 'quote', 'project', 'hours', 'invoice');
  CREATE TYPE "payload"."enum_website_roles_screen" AS ENUM('dashboard', 'board', 'project', 'my-week', 'invoice', 'portal', 'planner', 'report-builder', 'onboarding', 'agents');
  CREATE TABLE "payload"."website_steps" (
  	"_order" integer NOT NULL,
  	"_parent_id" integer NOT NULL,
  	"id" varchar PRIMARY KEY NOT NULL,
  	"scene" "payload"."enum_website_steps_scene" NOT NULL,
  	"title" varchar NOT NULL,
  	"text" varchar NOT NULL
  );
  
  CREATE TABLE "payload"."website_roles" (
  	"_order" integer NOT NULL,
  	"_parent_id" integer NOT NULL,
  	"id" varchar PRIMARY KEY NOT NULL,
  	"name" varchar NOT NULL,
  	"title" varchar NOT NULL,
  	"text" varchar NOT NULL,
  	"screen" "payload"."enum_website_roles_screen" DEFAULT 'dashboard' NOT NULL,
  	"picture_id" integer
  );
  
  CREATE TABLE "payload"."website_own" (
  	"_order" integer NOT NULL,
  	"_parent_id" integer NOT NULL,
  	"id" varchar PRIMARY KEY NOT NULL,
  	"title" varchar NOT NULL,
  	"text" varchar NOT NULL
  );
  
  CREATE TABLE "payload"."website_questions" (
  	"_order" integer NOT NULL,
  	"_parent_id" integer NOT NULL,
  	"id" varchar PRIMARY KEY NOT NULL,
  	"question" varchar NOT NULL,
  	"answer" varchar NOT NULL
  );
  
  CREATE TABLE "payload"."website" (
  	"id" serial PRIMARY KEY NOT NULL,
  	"shown" boolean DEFAULT true,
  	"front" boolean DEFAULT false,
  	"headline" varchar DEFAULT 'Run the work and the business around it.' NOT NULL,
  	"lead" varchar DEFAULT 'Keystead holds clients, quotes, projects, hours and invoices in one place. It is open source, and it runs on your own server.' NOT NULL,
  	"source" varchar DEFAULT 'https://github.com/laxmanprasadsomaraju/NEWTOOLMON-SCO',
  	"story_title" varchar DEFAULT 'Typed once. Paid once.' NOT NULL,
  	"story_text" varchar DEFAULT 'Follow one job through Keystead. Watch the figure at the bottom: nobody types it a second time.' NOT NULL,
  	"roles_title" varchar DEFAULT 'Everybody opens the same system and sees their own part.' NOT NULL,
  	"agents_title" varchar DEFAULT 'Let agents work, and keep the last word.' NOT NULL,
  	"agents_text" varchar DEFAULT 'Nearly everything you can do on the screen, an AI agent can do through MCP, the command line or the API. You decide what it may see and touch. Steps that matter wait for a person.' NOT NULL,
  	"own_title" varchar DEFAULT 'Yours, down to the database.' NOT NULL,
  	"start_title" varchar DEFAULT 'Running in three commands.' NOT NULL,
  	"start_text" varchar DEFAULT 'You need a machine with Docker. The first person to register owns the organisation.' NOT NULL,
  	"updated_at" timestamp(3) with time zone,
  	"created_at" timestamp(3) with time zone
  );
  
  ALTER TABLE "payload"."website_steps" ADD CONSTRAINT "website_steps_parent_id_fk" FOREIGN KEY ("_parent_id") REFERENCES "payload"."website"("id") ON DELETE cascade ON UPDATE no action;
  ALTER TABLE "payload"."website_roles" ADD CONSTRAINT "website_roles_picture_id_media_id_fk" FOREIGN KEY ("picture_id") REFERENCES "payload"."media"("id") ON DELETE set null ON UPDATE no action;
  ALTER TABLE "payload"."website_roles" ADD CONSTRAINT "website_roles_parent_id_fk" FOREIGN KEY ("_parent_id") REFERENCES "payload"."website"("id") ON DELETE cascade ON UPDATE no action;
  ALTER TABLE "payload"."website_own" ADD CONSTRAINT "website_own_parent_id_fk" FOREIGN KEY ("_parent_id") REFERENCES "payload"."website"("id") ON DELETE cascade ON UPDATE no action;
  ALTER TABLE "payload"."website_questions" ADD CONSTRAINT "website_questions_parent_id_fk" FOREIGN KEY ("_parent_id") REFERENCES "payload"."website"("id") ON DELETE cascade ON UPDATE no action;
  CREATE INDEX "website_steps_order_idx" ON "payload"."website_steps" USING btree ("_order");
  CREATE INDEX "website_steps_parent_id_idx" ON "payload"."website_steps" USING btree ("_parent_id");
  CREATE INDEX "website_roles_order_idx" ON "payload"."website_roles" USING btree ("_order");
  CREATE INDEX "website_roles_parent_id_idx" ON "payload"."website_roles" USING btree ("_parent_id");
  CREATE INDEX "website_roles_picture_idx" ON "payload"."website_roles" USING btree ("picture_id");
  CREATE INDEX "website_own_order_idx" ON "payload"."website_own" USING btree ("_order");
  CREATE INDEX "website_own_parent_id_idx" ON "payload"."website_own" USING btree ("_parent_id");
  CREATE INDEX "website_questions_order_idx" ON "payload"."website_questions" USING btree ("_order");
  CREATE INDEX "website_questions_parent_id_idx" ON "payload"."website_questions" USING btree ("_parent_id");`)
}

export async function down({ db, payload, req }: MigrateDownArgs): Promise<void> {
  await db.execute(sql`
   DROP TABLE "payload"."website_steps" CASCADE;
  DROP TABLE "payload"."website_roles" CASCADE;
  DROP TABLE "payload"."website_own" CASCADE;
  DROP TABLE "payload"."website_questions" CASCADE;
  DROP TABLE "payload"."website" CASCADE;
  DROP TYPE "payload"."enum_website_steps_scene";
  DROP TYPE "payload"."enum_website_roles_screen";`)
}
