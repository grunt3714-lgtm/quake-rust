/*
models_stubs.c -- the platform the model loaders (ref/model.c, ref/wad.c)
need in the models parity harness. It replaces stubs.c for this binary.

The difference that matters: the Hunk is a real stack, the way the engine's
is. Mod_LoadAliasModel measures its finished header with Hunk_LowMark and
Hunk_FreeToLowMark and copies that many bytes into the cache, so a calloc
Hunk would copy nothing. Every case starts from an empty hunk and zeroed
memory, so a case's output depends on that case alone.

Renderer pieces the loaders call (the palette table, the pixel size, the
checkerboard texture) are set as R_InitTextures and the d_* init set them
for the software renderer: 8-bit pixels. Nothing here reads a display.

Part of the parity harness; protected.
*/
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdarg.h>
#include <fcntl.h>
#include <unistd.h>
#include <sys/stat.h>
#include "quakedef.h"
#include "r_local.h"

/* ---- error paths ---- */
void Sys_Error (char *error, ...)
{
	va_list	argptr;

	fprintf (stdout, "SYSEXIT: ");
	va_start (argptr, error);
	vfprintf (stdout, error, argptr);
	va_end (argptr);
	fprintf (stdout, "\n");
	exit (3);
}

void Sys_Printf (char *fmt, ...)
{
	va_list	argptr;

	fprintf (stderr, "SYSPRINTF: ");
	va_start (argptr, fmt);
	vfprintf (stderr, fmt, argptr);
	va_end (argptr);
	fprintf (stderr, "\n");
}

void Con_Printf (char *fmt, ...)
{
	va_list	argptr;

	fprintf (stderr, "CONPrintf: ");
	va_start (argptr, fmt);
	vfprintf (stderr, fmt, argptr);
	va_end (argptr);
	fprintf (stderr, "\n");
}

void Con_DPrintf (char *fmt, ...)
{
	(void)fmt;
}

void Host_Error (char *error, ...) { (void)error; Sys_Error ("Host_Error"); }
void Draw_BeginDisc (void) {}
void Draw_EndDisc (void) {}

/* ---- the hunk: a stack, zeroed on every reset and on every free ---- */
#define HUNK_BYTES (256 * 1024 * 1024)
static byte	hunk_arena[HUNK_BYTES];
static int	hunk_used, hunk_high;

/* the search path's pack indexes are made in the hunk before any case (the
   engine keeps them for the whole run); cases reset only what is above them */
static int	hunk_base;

void Models_HunkBase (void)
{
	hunk_base = hunk_used;
}

void Models_HunkReset (void)
{
	if (hunk_high > hunk_base)
		memset (hunk_arena + hunk_base, 0, hunk_high - hunk_base);
	hunk_used = hunk_base;
	hunk_high = hunk_base;
}

void *Hunk_AllocName (int size, char *name)
{
	void *p;

	(void)name;
	if (size < 0)
		Sys_Error ("Hunk_AllocName: bad size %d", size);
	size = (size + 15) & ~15;
	if (hunk_used + size > HUNK_BYTES)
		Sys_Error ("Hunk_AllocName: out of memory");
	p = hunk_arena + hunk_used;
	hunk_used += size;
	if (hunk_used > hunk_high)
		hunk_high = hunk_used;
	return p;
}

void *Hunk_Alloc (int size)
{
	return Hunk_AllocName (size, "hunk");
}

void *Hunk_TempAlloc (int size)
{
	return Hunk_Alloc (size);
}

int Hunk_LowMark (void)
{
	return hunk_used;
}

void Hunk_FreeToLowMark (int mark)
{
	if (mark < 0 || mark > hunk_used)
		Sys_Error ("Hunk_FreeToLowMark: bad mark %d", mark);
	memset (hunk_arena + mark, 0, hunk_used - mark);
	hunk_used = mark;
}

void *Z_Malloc (int size)
{
	void *p = calloc (1, (size_t)size);

	if (!p)
		Sys_Error ("Z_Malloc: out of memory");
	return p;
}

void Z_Free (void *ptr) { free (ptr); }

/* ---- the cache: the model's data lives in c->data, as the engine's does ---- */
void *Cache_Check (cache_user_t *c)
{
	return c->data;
}

/* the cache is its own heap in the engine, not the hunk: the copy outlives
   the hunk space the loader frees after making it */
void *Cache_Alloc (cache_user_t *c, int size, char *name)
{
	(void)name;
	if (size < 0)
		Sys_Error ("Cache_Alloc: bad size %d", size);
	c->data = calloc (1, size ? (size_t)size : 1);
	if (!c->data)
		Sys_Error ("Cache_Alloc: out of memory");
	return c->data;
}

void Cache_Free (cache_user_t *c) { c->data = NULL; }
void Cache_Flush (void) {}

/* ---- filesystem: reads are real (POSIX) so the pak loader can open id's
   pak0.pak; writes are a loud stub, as in stubs.c ---- */
int Sys_FileOpenRead (char *path, int *handle)
{
	struct stat st;
	int fd = open (path, O_RDONLY);

	if (fd == -1)
	{
		*handle = -1;
		return -1;
	}
	if (fstat (fd, &st) == -1)
	{
		close (fd);
		*handle = -1;
		return -1;
	}
	*handle = fd;
	return (int)st.st_size;
}

int Sys_FileOpenWrite (char *path) { (void)path; Sys_Error ("stub Sys_FileOpenWrite"); return -1; }

int Sys_FileRead (int handle, void *data, int count)
{
	int total = 0;

	while (total < count)
	{
		ssize_t r = read (handle, (char *)data + total, (size_t)(count - total));
		if (r <= 0)
			break;
		total += (int)r;
	}
	return total;
}

int Sys_FileWrite (int handle, void *data, int count) { (void)handle; (void)data; (void)count; Sys_Error ("stub Sys_FileWrite"); return 0; }

void Sys_FileSeek (int handle, int position)
{
	if (lseek (handle, (off_t)position, SEEK_SET) == (off_t)-1)
		Sys_Error ("Sys_FileSeek: failed");
}

int Sys_FileTime (char *path) { (void)path; return -1; }

void Sys_FileClose (int handle)
{
	if (handle >= 0)
		close (handle);
}

void Sys_mkdir (char *path) { (void)path; }

/* ---- cvars and commands: the loaders register none ---- */
void Cvar_RegisterVariable (cvar_t *cv) { (void)cv; }
void Cvar_Set (char *var_name, char *value) { (void)var_name; (void)value; }
void Cmd_AddCommand (char *cmd_name, xcommand_t function) { (void)cmd_name; (void)function; }
void Cmd_RemoveCommand (char *cmd_name) { (void)cmd_name; }

/* ---- the renderer state the loaders touch: software renderer, 8-bit ---- */
int		r_pixbytes = 1;
unsigned short	d_8to16table[256];	/* only read when r_pixbytes == 2 */

texture_t	*r_notexture_mip;

/* the checkerboard default texture, built as R_InitTextures builds it */
void Models_InitNotexture (void)
{
	int		x, y, m;
	byte	*dest;

	r_notexture_mip = Hunk_AllocName (sizeof(texture_t) + 16*16+8*8+4*4+2*2, "notexture");

	r_notexture_mip->width = r_notexture_mip->height = 16;
	r_notexture_mip->offsets[0] = sizeof(texture_t);
	r_notexture_mip->offsets[1] = r_notexture_mip->offsets[0] + 16*16;
	r_notexture_mip->offsets[2] = r_notexture_mip->offsets[1] + 8*8;
	r_notexture_mip->offsets[3] = r_notexture_mip->offsets[2] + 4*4;

	for (m=0 ; m<4 ; m++)
	{
		dest = (byte *)r_notexture_mip + r_notexture_mip->offsets[m];
		for (y=0 ; y< (16>>m) ; y++)
			for (x=0 ; x< (16>>m) ; x++)
			{
				if (  (y< (8>>m) ) ^ (x< (8>>m) ) )
					*dest++ = 0;
				else
					*dest++ = 0xff;
			}
	}
}

/* ---- globals the loaders' translation units expect ---- */
/* the client state (r_sky.c names it; no client runs here) */
client_state_t cl;
quakeparms_t host_parms;
sizebuf_t net_message;
