/*
sound_stubs.c -- the platform the sound system (ref/snd_dma.c, ref/snd_mix.c,
ref/snd_mem.c) needs in the sound parity harness. It replaces stubs.c for this
binary. Part of the parity harness; protected.

What is real and what is replaced:
- The mixer, the channel code, the WAV reader and the resampler are the
  originals. So are COM_AddGameDirectory, COM_LoadFile and COM_FindFile
  (ref/common.c), which the sound loader calls to read "sound/<name>".
- The files are virtual: the case file says which bytes each sound name
  holds (op `sfx`), and the search path is the directory "/virtual". Sys_FileTime
  and Sys_FileOpenRead answer for those names only; every other path is absent.
- The DMA device is a buffer in memory with the format the case asks for.
  SNDDMA_GetDMAPos returns the position the case set (op `pos`), and
  SNDDMA_Submit does nothing: the buffer is the output.
- The hunk is a bump arena and the cache is calloc: each case runs in a fresh
  process (the harness forks), so nothing carries over between cases.
- Cvars are registered with their default strings (Cvar_RegisterVariable
  parses the string with Q_atof, as cvar.c does); the case sets their values.
- Nothing here reads a clock, a random source or a display. rand() is glibc's
  and the harness seeds it per case (op `seed`).
*/
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdarg.h>
#include "quakedef.h"
#include "sound.h"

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

	va_start (argptr, fmt);
	vfprintf (stderr, fmt, argptr);
	va_end (argptr);
}

void Con_Printf (char *fmt, ...)
{
	va_list	argptr;

	va_start (argptr, fmt);
	vfprintf (stderr, fmt, argptr);
	va_end (argptr);
}

void Con_DPrintf (char *fmt, ...)
{
	(void)fmt;
}

void Host_Error (char *error, ...)
{
	(void)error;
	Sys_Error ("Host_Error");
}

void Draw_BeginDisc (void) {}
void Draw_EndDisc (void) {}

/* ---- memory: a bump hunk and calloc'd cache blocks (each case is a fresh process) ---- */

#define HUNK_BYTES (64 * 1024 * 1024)
static byte	hunk_arena[HUNK_BYTES];
static int	hunk_used;

void *Hunk_AllocName (int size, char *name)
{
	void	*p;

	(void)name;
	if (size < 0)
		Sys_Error ("Hunk_AllocName: bad size %d", size);
	size = (size + 15) & ~15;
	if (hunk_used + size > HUNK_BYTES)
		Sys_Error ("Hunk_AllocName: out of memory");
	p = hunk_arena + hunk_used;
	hunk_used += size;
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
	void	*p = calloc (1, (size_t)size);

	if (!p)
		Sys_Error ("Z_Malloc: out of memory");
	return p;
}

void Z_Free (void *ptr)
{
	free (ptr);
}

void *Cache_Check (cache_user_t *c)
{
	return c->data;
}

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

void Cache_Free (cache_user_t *c)
{
	c->data = NULL;
}

void Cache_Flush (void) {}

/* ---- virtual files: the sound names the case registered (op `sfx`) ---- */

#define VF_MAX		64
#define VF_PREFIX	"/virtual/"

typedef struct
{
	char	path[MAX_QPATH + 8];	/* "sound/<name>", relative to /virtual */
	byte	*data;
	int		len;
	int		pos;
} vfile_t;

static vfile_t	vfiles[VF_MAX];
static int		nvfiles;

/* the harness adds a file: `path` is relative to the search directory */
void Sound_VirtualAdd (char *path, byte *data, int len)
{
	vfile_t	*f;

	if (nvfiles == VF_MAX)
		Sys_Error ("Sound_VirtualAdd: too many files");
	f = &vfiles[nvfiles++];
	strncpy (f->path, path, sizeof(f->path) - 1);
	f->path[sizeof(f->path) - 1] = 0;
	f->data = data;
	f->len = len;
	f->pos = 0;
}

static vfile_t *vf_find (char *path)
{
	int		i;

	if (strncmp (path, VF_PREFIX, strlen (VF_PREFIX)))
		return NULL;
	path += strlen (VF_PREFIX);
	for (i = 0 ; i < nvfiles ; i++)
		if (!strcmp (vfiles[i].path, path))
			return &vfiles[i];
	return NULL;
}

/* one file is open at a time: COM_LoadFile opens, reads and closes */
static vfile_t	*open_file;

int Sys_FileTime (char *path)
{
	return vf_find (path) ? 1 : -1;
}

int Sys_FileOpenRead (char *path, int *handle)
{
	vfile_t	*f = vf_find (path);

	if (!f)
	{
		*handle = -1;
		return -1;
	}
	f->pos = 0;
	open_file = f;
	*handle = 1;
	return f->len;
}

int Sys_FileOpenWrite (char *path)
{
	(void)path;
	Sys_Error ("sound harness: Sys_FileOpenWrite");
	return -1;
}

int Sys_FileRead (int handle, void *data, int count)
{
	int		n;

	if (handle != 1 || !open_file)
		Sys_Error ("sound harness: Sys_FileRead on no file");
	n = open_file->len - open_file->pos;
	if (n > count)
		n = count;
	if (n < 0)
		n = 0;
	memcpy (data, open_file->data + open_file->pos, n);
	open_file->pos += n;
	return n;
}

int Sys_FileWrite (int handle, void *data, int count)
{
	(void)handle; (void)data; (void)count;
	Sys_Error ("sound harness: Sys_FileWrite");
	return 0;
}

void Sys_FileSeek (int handle, int position)
{
	(void)handle;
	open_file->pos = position;
}

void Sys_FileClose (int handle)
{
	(void)handle;
	open_file = NULL;
}

void Sys_mkdir (char *path)
{
	(void)path;
}

/* ---- cvars and commands: the defaults are registered as cvar.c does; the
   sound code calls Cvar_Set only from S_Init's loadas8bit path, which the
   harness never runs ---- */

void Cvar_RegisterVariable (cvar_t *cv)
{
	cv->value = Q_atof (cv->string);
}

void Cvar_Set (char *var_name, char *value)
{
	(void)var_name; (void)value;
	Sys_Error ("sound harness: Cvar_Set");
}

void Cmd_AddCommand (char *cmd_name, xcommand_t function)
{
	(void)cmd_name; (void)function;
}

void Cmd_RemoveCommand (char *cmd_name)
{
	(void)cmd_name;
}

int Cmd_Argc (void)
{
	return 0;
}

char *Cmd_Argv (int arg)
{
	(void)arg;
	return "";
}

/* ---- the world: the harness never loads a map, so cl.worldmodel stays NULL
   and the ambient sounds are never looked up in a leaf ---- */

mleaf_t *Mod_PointInLeaf (vec3_t p, model_t *model)
{
	(void)p; (void)model;
	Sys_Error ("sound harness: Mod_PointInLeaf");
	return NULL;
}

/* ---- the DMA device: a buffer in memory, in the format the case asked for ---- */

int		sndcfg_speed = 22050, sndcfg_bits = 16, sndcfg_channels = 2, sndcfg_samples = 4096;

qboolean SNDDMA_Init (void)
{
	int		bytes;

	sn.channels = sndcfg_channels;
	sn.samples = sndcfg_samples;
	sn.samplebits = sndcfg_bits;
	sn.speed = sndcfg_speed;
	sn.submission_chunk = 1;
	sn.samplepos = 0;
	sn.splitbuffer = 0;
	sn.gamealive = true;
	sn.soundalive = true;
	bytes = sn.samples * sn.samplebits / 8;
	sn.buffer = calloc (1, bytes ? (size_t)bytes : 1);
	if (!sn.buffer)
		Sys_Error ("SNDDMA_Init: out of memory");
	shm = &sn;
	return 1;
}

int SNDDMA_GetDMAPos (void)
{
	return sn.samplepos;
}

void SNDDMA_Submit (void)
{
}

void SNDDMA_Shutdown (void)
{
}

/* ---- globals the sound code and common.c expect ---- */

client_state_t	cl;
quakeparms_t	host_parms;
double			host_frametime;
sizebuf_t	net_message;
