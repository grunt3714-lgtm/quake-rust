/*
models_harness.c -- parity harness for the model loaders (ref/model.c) and the
WAD reader (ref/wad.c), the engine:models item of swarm.yaml.

Reads a case file on stdin, one case per line:

    models initdir <hex dir>        COM_AddGameDirectory(dir): the directory
                                    holds pak0.pak; prints "initdir <modified>"
    models load <hex name>          Mod_ForName(name, false) in a fresh model
                                    table and hunk, then dumps everything the
                                    loader made (see dump_*); "null" when the
                                    name is not in the search path
    models wad <hex name>           W_LoadWadFile(name), then every lump
    models lookup <hex wad> <hex>   W_LoadWadFile(wad), W_GetLumpinfo(name):
                                    the lump's index, position, size, type, data

Output: one line per case. Every value is a space-separated token: decimal
integers, floats as the 8 hex digits of their bit pattern, byte blobs as one
hex run ("-" when empty), and "null" for a NULL pointer. A pointer is printed
as the index it has in its array (-1 for NULL) so that the output does not
depend on where the hunk put things. Sections start with a keyword token.

Each load case starts from an empty model table and an empty hunk, so a case's
output depends only on its own input. The loaders are the originals; only the
platform (models_stubs.c) is replaced.

Part of the parity harness; protected.
*/
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include "quakedef.h"
#include "r_local.h"

/* the reference under test */
void COM_AddGameDirectory (char *dir);
extern qboolean com_modified;
void Models_HunkReset (void);
void Models_HunkBase (void);
void Models_InitNotexture (void);
model_t *Mod_ForName (char *name, qboolean crash);
void W_LoadWadFile (char *filename);
lumpinfo_t *W_GetLumpinfo (char *name);
extern int wad_numlumps;
extern lumpinfo_t *wad_lumps;
extern byte *wad_base;
extern model_t mod_known[];
extern int mod_numknown;
extern texture_t *r_notexture_mip;
short ShortSwap (short l);
short ShortNoSwap (short l);
int LongSwap (int l);
int LongNoSwap (int l);
float FloatSwap (float f);
float FloatNoSwap (float f);
extern qboolean bigendien;
extern byte newsky[128*256];
extern byte bottomsky[128*131];
extern byte bottommask[128*131];

static void unhex_name (char *buf, int max, const char *s, int *len)
{
	int n = 0;

	while (*s && *s != ' ')
	{
		int hi, lo;
		char a = s[0], b = s[1];

		if (!b || n + 1 >= max)
		{
			fprintf (stderr, "unhex: bad length\n");
			exit (4);
		}
		hi = (a >= 'a' && a <= 'f') ? a - 'a' + 10 : (a >= '0' && a <= '9') ? a - '0' : -1;
		lo = (b >= 'a' && b <= 'f') ? b - 'a' + 10 : (b >= '0' && b <= '9') ? b - '0' : -1;
		if (hi < 0 || lo < 0)
		{
			fprintf (stderr, "unhex: bad digit\n");
			exit (4);
		}
		buf[n++] = (char)((hi << 4) | lo);
		s += 2;
	}
	buf[n] = 0;
	*len = n;
}

/* ------------------------------------------------------------------ output */

static void d_int (long v)
{
	printf (" %ld", v);
}

static void d_float (float f)
{
	union { float f; unsigned int u; } x;

	x.f = f;
	printf (" %08x", x.u);
}

static void d_null (void)
{
	printf (" null");
}

static void d_kw (const char *kw)
{
	printf (" %s", kw);
}

static void d_blob (const void *p, size_t n)
{
	const unsigned char *b = (const unsigned char *)p;
	size_t i;

	if (!n)
	{
		printf (" -");
		return;
	}
	printf (" ");
	for (i = 0; i < n; i++)
		printf ("%02x", b[i]);
}

static void d_floats (const float *f, int n)
{
	int i;

	for (i = 0; i < n; i++)
		d_float (f[i]);
}

static void d_vec3 (const float *v)
{
	d_float (v[0]);
	d_float (v[1]);
	d_float (v[2]);
}

/* the lump lengths of a brush model, read from its own header */
static int lump_len (const byte *file, int lump)
{
	const dheader_t *h = (const dheader_t *)file;

	return LittleLong (h->lumps[lump].filelen);
}

/* index of p among n items of size stride from base; -1 for NULL, -2 for a
   pointer outside the array */
static long index_of (const void *p, const void *base, int n, size_t stride)
{
	long d;

	if (!p)
		return -1;
	d = (long)(((const char *)p - (const char *)base));
	if (d < 0 || (size_t)d % stride || (size_t)d / stride >= (size_t)n)
		return -2;
	return d / (long)stride;
}

static void d_index (const void *p, const void *base, int n, size_t stride)
{
	d_int (index_of (p, base, n, stride));
}

/* ------------------------------------------------------------- scalars */

static void dump_model_scalars (model_t *m)
{
	int i;

	d_kw ("model");
	d_blob (m->name, strlen (m->name));
	d_int (m->needload);
	d_int (m->type);
	d_int (m->numframes);
	d_int (m->synctype);
	d_int (m->flags);
	d_vec3 (m->mins);
	d_vec3 (m->maxs);
	d_float (m->radius);
	d_int (m->firstmodelsurface);
	d_int (m->nummodelsurfaces);
	d_int (m->numsubmodels);
	d_int (m->numplanes);
	d_int (m->numleafs);
	d_int (m->numvertexes);
	d_int (m->numedges);
	d_int (m->numnodes);
	d_int (m->numtexinfo);
	d_int (m->numsurfaces);
	d_int (m->numsurfedges);
	d_int (m->numclipnodes);
	d_int (m->nummarksurfaces);
	d_int (m->numtextures);
	for (i = 0; i < MAX_MAP_HULLS; i++)
	{
		hull_t *h = &m->hulls[i];

		d_kw ("hull");
		d_int (h->firstclipnode);
		d_int (h->lastclipnode);
		d_vec3 (h->clip_mins);
		d_vec3 (h->clip_maxs);
		/* which array the hull's planes and clipnodes are: -1 NULL,
		   0 the model's own, 1 another (hull 0 makes its own clipnodes) */
		d_int (h->planes == NULL ? -1 : (h->planes == m->planes ? 0 : 1));
		d_int (h->clipnodes == NULL ? -1 : (h->clipnodes == m->clipnodes ? 1 : 0));
	}
}

/* ------------------------------------------------------- brush sections */

static long tex_index (model_t *m, texture_t *t)
{
	int j;

	if (!t)
		return -1;
	if (t == r_notexture_mip)
		return -2;
	for (j = 0; j < m->numtextures; j++)
		if (m->textures[j] == t)
			return j;
	return -3;
}

static void dump_brush (model_t *m, const byte *file)
{
	int i, j, sky = 0, nleafs;

	d_kw ("submodels");
	d_int (m->numsubmodels);
	for (i = 0; i < m->numsubmodels; i++)
	{
		dmodel_t *bm = &m->submodels[i];

		d_vec3 (bm->mins);
		d_vec3 (bm->maxs);
		d_vec3 (bm->origin);
		for (j = 0; j < MAX_MAP_HULLS; j++)
			d_int (bm->headnode[j]);
		d_int (bm->visleafs);
		d_int (bm->firstface);
		d_int (bm->numfaces);
	}

	d_kw ("planes");
	d_int (m->numplanes);
	for (i = 0; i < m->numplanes; i++)
	{
		mplane_t *p = &m->planes[i];

		d_vec3 (p->normal);
		d_float (p->dist);
		d_int (p->type);
		d_int (p->signbits);
	}

	d_kw ("vertexes");
	d_int (m->numvertexes);
	for (i = 0; i < m->numvertexes; i++)
		d_vec3 (m->vertexes[i].position);

	d_kw ("edges");
	d_int (m->numedges);
	for (i = 0; i < m->numedges; i++)
	{
		d_int (m->edges[i].v[0]);
		d_int (m->edges[i].v[1]);
	}

	d_kw ("surfedges");
	d_int (m->numsurfedges);
	for (i = 0; i < m->numsurfedges; i++)
		d_int (m->surfedges[i]);

	d_kw ("textures");
	d_int (m->numtextures);
	for (i = 0; i < m->numtextures; i++)
	{
		texture_t *tx = m->textures[i];
		size_t pixels;

		if (!tx)
		{
			d_null ();
			continue;
		}
		if (!strncmp (tx->name, "sky", 3))
			sky = 1;
		d_blob (tx->name, sizeof (tx->name));
		d_int (tx->width);
		d_int (tx->height);
		d_int (tx->anim_total);
		d_int (tx->anim_min);
		d_int (tx->anim_max);
		d_int (tex_index (m, tx->anim_next));
		d_int (tex_index (m, tx->alternate_anims));
		for (j = 0; j < MIPLEVELS; j++)
			d_int (tx->offsets[j]);
		/* the pixels follow the texture_t: the loader's own sizing */
		pixels = tx->width * tx->height / 64 * 85;
		d_blob (tx + 1, pixels);
	}

	d_kw ("lighting");
	if (m->lightdata)
		d_blob (m->lightdata, lump_len (file, LUMP_LIGHTING));
	else
		d_null ();

	d_kw ("visdata");
	if (m->visdata)
		d_blob (m->visdata, lump_len (file, LUMP_VISIBILITY));
	else
		d_null ();

	d_kw ("entities");
	if (m->entities)
		d_blob (m->entities, lump_len (file, LUMP_ENTITIES));
	else
		d_null ();

	d_kw ("texinfo");
	d_int (m->numtexinfo);
	for (i = 0; i < m->numtexinfo; i++)
	{
		mtexinfo_t *t = &m->texinfo[i];

		d_floats (&t->vecs[0][0], 4);
		d_floats (&t->vecs[1][0], 4);
		d_float (t->mipadjust);
		d_int (tex_index (m, t->texture));
		d_int (t->flags);
	}

	nleafs = lump_len (file, LUMP_LEAFS) / sizeof (dleaf_t);

	d_kw ("surfaces");
	d_int (m->numsurfaces);
	for (i = 0; i < m->numsurfaces; i++)
	{
		msurface_t *s = &m->surfaces[i];

		d_index (s->plane, m->planes, m->numplanes, sizeof (mplane_t));
		d_int (s->flags);
		d_int (s->firstedge);
		d_int (s->numedges);
		d_int (s->texturemins[0]);
		d_int (s->texturemins[1]);
		d_int (s->extents[0]);
		d_int (s->extents[1]);
		d_index (s->texinfo, m->texinfo, m->numtexinfo, sizeof (mtexinfo_t));
		for (j = 0; j < MAXLIGHTMAPS; j++)
			d_int (s->styles[j]);
		if (s->samples)
			d_int ((long)(s->samples - m->lightdata));
		else
			d_int (-1);
	}

	d_kw ("marksurfaces");
	d_int (m->nummarksurfaces);
	for (i = 0; i < m->nummarksurfaces; i++)
		d_index (m->marksurfaces[i], m->surfaces, m->numsurfaces, sizeof (msurface_t));

	/* the leaf count is the lump's, not numleafs: the submodel loop
	   overwrites numleafs with each submodel's visleafs */
	d_kw ("leafs");
	{
		d_int (nleafs);
		for (i = 0; i < nleafs; i++)
		{
			mleaf_t *l = &m->leafs[i];

			d_blob (l->minmaxs, sizeof (l->minmaxs));
			d_int (l->contents);
			d_index (l->firstmarksurface, m->marksurfaces, m->nummarksurfaces, sizeof (msurface_t *));
			d_int (l->nummarksurfaces);
			if (l->compressed_vis)
				d_int ((long)(l->compressed_vis - m->visdata));
			else
				d_int (-1);
			d_blob (l->ambient_sound_level, NUM_AMBIENTS);
		}
	}

	d_kw ("nodes");
	d_int (m->numnodes);
	for (i = 0; i < m->numnodes; i++)
	{
		mnode_t *n = &m->nodes[i];

		d_int (n->contents);
		d_blob (n->minmaxs, sizeof (n->minmaxs));
		d_index (n->parent, m->nodes, m->numnodes, sizeof (mnode_t));
		d_index (n->plane, m->planes, m->numplanes, sizeof (mplane_t));
		for (j = 0; j < 2; j++)
		{
			mnode_t *c = n->children[j];

			/* a leaf child is printed as -1 - leaf index, as in the file */
			if (c->contents < 0)
				d_int (-1 - index_of (c, m->leafs, nleafs, sizeof (mleaf_t)));
			else
				d_index (c, m->nodes, m->numnodes, sizeof (mnode_t));
		}
		d_int (n->firstsurface);
		d_int (n->numsurfaces);
	}

	d_kw ("clipnodes");
	d_int (m->numclipnodes);
	for (i = 0; i < m->numclipnodes; i++)
	{
		d_int (m->clipnodes[i].planenum);
		d_int (m->clipnodes[i].children[0]);
		d_int (m->clipnodes[i].children[1]);
	}

	/* hull 0 is the drawing tree copied into clipnodes by Mod_MakeHull0 */
	d_kw ("hull0");
	if (m->hulls[0].clipnodes)
	{
		int n = m->hulls[0].lastclipnode + 1;

		d_int (n);
		for (i = 0; i < n; i++)
		{
			d_int (m->hulls[0].clipnodes[i].planenum);
			d_int (m->hulls[0].clipnodes[i].children[0]);
			d_int (m->hulls[0].clipnodes[i].children[1]);
		}
	}
	else
		d_null ();

	/* R_InitSky (called for each sky texture) fills these renderer arrays */
	if (sky)
	{
		d_kw ("sky");
		d_blob (newsky, sizeof (newsky));
		d_blob (bottomsky, sizeof (bottomsky));
		d_blob (bottommask, sizeof (bottommask));
	}
}

/* ------------------------------------------------------ alias sections */

static void dump_alias (model_t *m)
{
	aliashdr_t	*h = (aliashdr_t *)m->cache.data;
	mdl_t		*pm = (mdl_t *)((byte *)h + h->model);
	int			i, j, k;
	int			pix;

	d_kw ("alias");
	d_vec3 (pm->scale);
	d_vec3 (pm->scale_origin);
	d_float (pm->boundingradius);
	d_vec3 (pm->eyeposition);
	d_int (pm->numskins);
	d_int (pm->skinwidth);
	d_int (pm->skinheight);
	d_int (pm->numverts);
	d_int (pm->numtris);
	d_int (pm->numframes);
	d_int (pm->synctype);
	d_int (pm->flags);
	d_float (pm->size);

	pix = pm->skinwidth * pm->skinheight;
	for (i = 0; i < pm->numskins; i++)
	{
		maliasskindesc_t *sd = (maliasskindesc_t *)((byte *)h + h->skindesc) + i;

		d_kw ("skin");
		d_int (sd->type);
		if (sd->type == ALIAS_SKIN_SINGLE)
			d_blob ((byte *)h + sd->skin, pix);
		else
		{
			maliasskingroup_t *g = (maliasskingroup_t *)((byte *)h + sd->skin);

			d_int (g->numskins);
			d_floats ((float *)((byte *)h + g->intervals), g->numskins);
			for (j = 0; j < g->numskins; j++)
				d_blob ((byte *)h + g->skindescs[j].skin, pix);
		}
	}

	d_kw ("stverts");
	for (i = 0; i < pm->numverts; i++)
	{
		stvert_t *st = (stvert_t *)((byte *)h + h->stverts) + i;

		d_int (st->onseam);
		d_int (st->s);
		d_int (st->t);
	}

	d_kw ("triangles");
	for (i = 0; i < pm->numtris; i++)
	{
		mtriangle_t *t = (mtriangle_t *)((byte *)h + h->triangles) + i;

		d_int (t->facesfront);
		d_int (t->vertindex[0]);
		d_int (t->vertindex[1]);
		d_int (t->vertindex[2]);
	}

	d_kw ("frames");
	for (i = 0; i < pm->numframes; i++)
	{
		maliasframedesc_t *fd = &h->frames[i];

		d_int (fd->type);
		d_blob (fd->name, sizeof (fd->name));
		d_int (fd->bboxmin.v[0]);
		d_int (fd->bboxmin.v[1]);
		d_int (fd->bboxmin.v[2]);
		d_int (fd->bboxmin.lightnormalindex);
		d_int (fd->bboxmax.v[0]);
		d_int (fd->bboxmax.v[1]);
		d_int (fd->bboxmax.v[2]);
		d_int (fd->bboxmax.lightnormalindex);
		if (fd->type == ALIAS_SINGLE)
		{
			trivertx_t *fv = (trivertx_t *)((byte *)h + fd->frame);

			for (j = 0; j < pm->numverts; j++)
			{
				d_int (fv[j].v[0]);
				d_int (fv[j].v[1]);
				d_int (fv[j].v[2]);
				d_int (fv[j].lightnormalindex);
			}
		}
		else
		{
			maliasgroup_t *g = (maliasgroup_t *)((byte *)h + fd->frame);

			d_int (g->numframes);
			d_floats ((float *)((byte *)h + g->intervals), g->numframes);
			for (k = 0; k < g->numframes; k++)
			{
				maliasgroupframedesc_t *sub = &g->frames[k];
				trivertx_t *fv = (trivertx_t *)((byte *)h + sub->frame);

				d_int (sub->bboxmin.v[0]);
				d_int (sub->bboxmin.v[1]);
				d_int (sub->bboxmin.v[2]);
				d_int (sub->bboxmax.v[0]);
				d_int (sub->bboxmax.v[1]);
				d_int (sub->bboxmax.v[2]);
				for (j = 0; j < pm->numverts; j++)
				{
					d_int (fv[j].v[0]);
					d_int (fv[j].v[1]);
					d_int (fv[j].v[2]);
					d_int (fv[j].lightnormalindex);
				}
			}
		}
	}
}

/* ----------------------------------------------------- sprite sections */

static void dump_sprite_frame (mspriteframe_t *f)
{
	d_int (f->width);
	d_int (f->height);
	d_float (f->up);
	d_float (f->down);
	d_float (f->left);
	d_float (f->right);
	d_blob (f->pixels, (size_t)f->width * (size_t)f->height);
}

static void dump_sprite (model_t *m)
{
	msprite_t	*sp = (msprite_t *)m->cache.data;
	int			i, j;

	d_kw ("sprite");
	d_int (sp->type);
	d_int (sp->maxwidth);
	d_int (sp->maxheight);
	d_int (sp->numframes);
	d_float (sp->beamlength);
	for (i = 0; i < sp->numframes; i++)
	{
		mspriteframedesc_t *fd = &sp->frames[i];

		d_int (fd->type);
		if (fd->type == SPR_SINGLE)
			dump_sprite_frame (fd->frameptr);
		else
		{
			mspritegroup_t *g = (mspritegroup_t *)fd->frameptr;

			d_int (g->numframes);
			d_floats (g->intervals, g->numframes);
			for (j = 0; j < g->numframes; j++)
				dump_sprite_frame (g->frames[j]);
		}
	}
}

/* ----------------------------------------------------------- the cases */

/* everything the load of one name left in the model table */
static void dump_load (model_t *first, const byte *file)
{
	int i;

	d_kw ("models");
	d_int (mod_numknown);
	for (i = 0; i < mod_numknown; i++)
		dump_model_scalars (&mod_known[i]);

	if (first->type == mod_brush)
		dump_brush (first, file);
	else if (first->type == mod_alias)
		dump_alias (first);
	else if (first->type == mod_sprite)
		dump_sprite (first);
}

static void dump_wad (void)
{
	int i;

	d_kw ("wad");
	d_int (wad_numlumps);
	for (i = 0; i < wad_numlumps; i++)
	{
		lumpinfo_t *l = &wad_lumps[i];

		d_kw ("lump");
		d_int (l->filepos);
		d_int (l->disksize);
		d_int (l->size);
		d_int (l->type);
		d_blob (l->name, sizeof (l->name));
		d_blob (wad_base + l->filepos, l->size);
	}
}

int main (void)
{
	char	line[8192];

	/* the byte-order function pointers, as COM_Init sets them on a
	   little-endian machine; the loaders call through them */
	bigendien = false;
	BigShort = ShortSwap;
	LittleShort = ShortNoSwap;
	BigLong = LongSwap;
	LittleLong = LongNoSwap;
	BigFloat = FloatSwap;
	LittleFloat = FloatNoSwap;

	while (fgets (line, sizeof (line), stdin))
	{
		char	*nl = strchr (line, '\n');
		char	*p, *group, *op;
		char	a1[4096], a2[4096];
		int		n1, n2;

		if (nl)
			*nl = 0;
		p = line;
		group = p;
		while (*p && *p != ' ')
			p++;
		if (*p)
			*p++ = 0;
		op = p;
		while (*p && *p != ' ')
			p++;
		if (*p)
			*p++ = 0;
		while (*p == ' ')
			p++;
		if (!group[0] || !op[0])
			continue;
		if (strcmp (group, "models"))
		{
			fprintf (stderr, "unknown group %s\n", group);
			exit (4);
		}

		if (!strcmp (op, "initdir"))
		{
			unhex_name (a1, sizeof (a1), p, &n1);
			COM_AddGameDirectory (a1);
			Models_HunkBase ();
			printf ("initdir %d", com_modified ? 1 : 0);
		}
		else if (!strcmp (op, "load"))
		{
			model_t *mod;
			byte *file;

			unhex_name (a1, sizeof (a1), p, &n1);
			/* every load starts from an empty model table and hunk */
			Models_HunkReset ();
			Models_InitNotexture ();
			memset (mod_known, 0, sizeof (model_t) * 256);
			mod_numknown = 0;
			memset (newsky, 0, sizeof (newsky));
			memset (bottomsky, 0, sizeof (bottomsky));
			memset (bottommask, 0, sizeof (bottommask));

			mod = Mod_ForName (a1, false);
			if (!mod)
				d_null ();
			else
			{
				/* the file's own bytes, for its lump lengths */
				file = COM_LoadHunkFile (a1);
				if (!file)
					Sys_Error ("models: %s vanished", a1);
				dump_load (mod, file);
			}
		}
		else if (!strcmp (op, "wad"))
		{
			unhex_name (a1, sizeof (a1), p, &n1);
			Models_HunkReset ();
			W_LoadWadFile (a1);
			dump_wad ();
		}
		else if (!strcmp (op, "lookup"))
		{
			lumpinfo_t *l;

			unhex_name (a1, sizeof (a1), p, &n1);
			while (*p && *p != ' ')
				p++;
			while (*p == ' ')
				p++;
			unhex_name (a2, sizeof (a2), p, &n2);
			Models_HunkReset ();
			W_LoadWadFile (a1);
			l = W_GetLumpinfo (a2);
			d_kw ("lump");
			d_int (l - wad_lumps);
			d_int (l->filepos);
			d_int (l->size);
			d_int (l->type);
			d_blob (wad_base + l->filepos, l->size);
		}
		else
		{
			fprintf (stderr, "unknown op %s %s\n", group, op);
			exit (4);
		}
		putchar ('\n');
		fflush (stdout);
	}
	return 0;
}
