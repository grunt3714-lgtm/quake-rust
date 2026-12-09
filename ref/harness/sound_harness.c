/*
sound_harness.c -- parity harness for the sound system (ref/snd_dma.c,
ref/snd_mix.c, ref/snd_mem.c), the engine:sound item of swarm.yaml.

Reads a case file on stdin, one case per line. A case is a script of
operations separated by the token ";", run in a fresh process (the harness
forks for each case, so no state carries over):

    seed N                       srand(N): glibc's rand() picks the skip for
                                 identical sounds started in one frame
    set NAME F                   a sound cvar's value (F: float bits, 8 hex
                                 digits); NAME is one of the cvars below
    sfx NAME WAV|-               the file sound/NAME holds these bytes (WAV hex),
                                 or no file at all ("-")
    cfg SPEED BITS CHANNELS SAMPLES
                                 the device: S_Startup (SNDDMA_Init), the
                                 scale table, the sfx table, S_StopAllSounds(true)
    precache NAME                S_PrecacheSound(NAME)
    start ENT CHAN NAME X Y Z VOL ATT
                                 S_PrecacheSound(NAME), then S_StartSound
    static NAME X Y Z VOL ATT    S_PrecacheSound(NAME), then S_StaticSound
    local NAME                   S_LocalSound(NAME)
    stop ENT CHAN                S_StopSound
    stopall CLEAR                S_StopAllSounds(CLEAR)
    clear                        S_ClearBuffer
    viewentity N                 cl.viewentity
    block N                      snd_blocked
    pos N                        the DMA position (samplepos)
    update 12 floats            S_Update(origin, forward, right, up)
    extra                        S_ExtraUpdate
    dump                         print the state (below)

NAME is hex (the bytes of the sound name, e.g. "misc/menu1.wav"); "-" is the
empty name. Integers are decimal; floats are the 8 hex digits of their IEEE
bit pattern. WAV is hex; "-" when the file is absent.

Cvars: volume, bgmvolume, nosound, precache, loadas8bit, bgmbuffer,
ambient_level, ambient_fade, snd_noextraupdate, snd_show, _snd_mixahead.
Each starts at its default string, parsed as cvar.c parses it.

Output: one line per case. "dump" prints, on that line:
    dump <paintedtime> <soundtime> <total_channels> <buffer hex>
and then, for each channel i below total_channels:
    ch <i> <sfx NAME hex or -> <leftvol> <rightvol> <end> <pos> <looping>
       <entnum> <entchannel> <master_vol> <dist_mult bits> <x> <y> <z> (bits)
The buffer is shm->buffer as the mixer left it (samples * bits / 8 bytes).
A case whose process fails prints "status N" (its exit code, -1 when killed by
a signal) in place of its output.

Part of the parity harness; protected.
*/
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <unistd.h>
#include <sys/wait.h>
#include "quakedef.h"
#include "sound.h"

/* the sound system (ref/snd_dma.c, ref/snd_mix.c, ref/snd_mem.c) */
extern cvar_t	volume, bgmvolume, nosound, precache, loadas8bit, bgmbuffer;
extern cvar_t	ambient_level, ambient_fade, snd_noextraupdate, snd_show, _snd_mixahead;
extern int		sndcfg_speed, sndcfg_bits, sndcfg_channels, sndcfg_samples;
extern int		sound_started, total_channels, paintedtime, soundtime, num_sfx;
extern int		snd_blocked;
extern channel_t	channels[];
extern volatile dma_t	sn;
extern void	S_Startup (void);
extern void	S_StartSound (int entnum, int entchannel, sfx_t *sfx, vec3_t origin, float fvol, float attenuation);
extern void	S_StaticSound (sfx_t *sfx, vec3_t origin, float vol, float attenuation);
extern void	S_StopSound (int entnum, int entchannel);
extern void	S_StopAllSounds (qboolean clear);
extern void	S_ClearBuffer (void);
extern void	S_Update (vec3_t origin, vec3_t forward, vec3_t right, vec3_t up);
extern void	S_ExtraUpdate (void);
extern sfx_t	*S_PrecacheSound (char *name);
extern void	S_LocalSound (char *sound);
extern void	SND_InitScaletable (void);
extern void	Sound_VirtualAdd (char *path, byte *data, int len);
extern sfx_t	*known_sfx;
extern void	COM_AddGameDirectory (char *dir);
extern qboolean	bigendien;
short ShortSwap (short l);
short ShortNoSwap (short l);
int LongSwap (int l);
int LongNoSwap (int l);
float FloatSwap (float f);
float FloatNoSwap (float f);
extern volatile dma_t	*shm;
extern qboolean	snd_initialized;

#define	MAX_CASE	(1 << 22)

/* ---- argument parsing ---- */

static char	*cur;

static char *next_tok (void)
{
	char	*t;

	for (;;)
	{
		while (*cur == ' ')
			cur++;
		if (!*cur)
		{
			fprintf (stderr, "sound harness: case ends too soon\n");
			exit (4);
		}
		t = cur;
		while (*cur && *cur != ' ')
			cur++;
		if (*cur)
			*cur++ = 0;
		if (!strcmp (t, ";"))
			continue;
		return t;
	}
}

static int tok_int (void)
{
	return (int)strtol (next_tok (), NULL, 10);
}

static float tok_float (void)
{
	char	*t = next_tok ();
	uint32_t	bits = (uint32_t)strtoul (t, NULL, 16);
	float	f;

	memcpy (&f, &bits, 4);
	return f;
}

/* a hex token into a buffer; "-" is the empty value. Returns the length. */
static int tok_hex (unsigned char *out, int cap)
{
	char	*t = next_tok ();
	int		n = 0;

	if (!strcmp (t, "-"))
		return 0;
	while (t[0] && t[1])
	{
		unsigned int v;

		if (n >= cap)
		{
			fprintf (stderr, "sound harness: hex argument too long\n");
			exit (4);
		}
		if (sscanf (t, "%2x", &v) != 1)
		{
			fprintf (stderr, "sound harness: bad hex\n");
			exit (4);
		}
		out[n++] = (unsigned char)v;
		t += 2;
	}
	return n;
}

static char name_buf[MAX_QPATH + 8];

/* a hex name into name_buf, NUL-terminated (the name is a C string) */
static char *tok_name (void)
{
	unsigned char	raw[MAX_QPATH];
	int				n = tok_hex (raw, sizeof (raw) - 1);

	memcpy (name_buf, raw, n);
	name_buf[n] = 0;
	return name_buf;
}

/* ---- the cvars the case may set ---- */

static cvar_t *cvar_named (char *name)
{
	static cvar_t	*all[] = {
		&volume, &bgmvolume, &nosound, &precache, &loadas8bit, &bgmbuffer,
		&ambient_level, &ambient_fade, &snd_noextraupdate, &snd_show, &_snd_mixahead
	};
	size_t	i;

	for (i = 0 ; i < sizeof (all) / sizeof (all[0]) ; i++)
		if (!strcmp (all[i]->name, name))
			return all[i];
	fprintf (stderr, "sound harness: unknown cvar %s\n", name);
	exit (4);
	return NULL;
}

/* every case starts with the cvars at their defaults, as S_Init registers them */
static void register_cvars (void)
{
	Cvar_RegisterVariable (&volume);
	Cvar_RegisterVariable (&bgmvolume);
	Cvar_RegisterVariable (&nosound);
	Cvar_RegisterVariable (&precache);
	Cvar_RegisterVariable (&loadas8bit);
	Cvar_RegisterVariable (&bgmbuffer);
	Cvar_RegisterVariable (&ambient_level);
	Cvar_RegisterVariable (&ambient_fade);
	Cvar_RegisterVariable (&snd_noextraupdate);
	Cvar_RegisterVariable (&snd_show);
	Cvar_RegisterVariable (&_snd_mixahead);
}

/* ---- the dump ---- */

static void put_hex (const unsigned char *p, int n)
{
	int		i;

	if (!n)
	{
		printf ("-");
		return;
	}
	for (i = 0 ; i < n ; i++)
		printf ("%02x", p[i]);
}

static void put_bits (float f)
{
	uint32_t	bits;

	memcpy (&bits, &f, 4);
	printf ("%08x", bits);
}

static void dump_state (void)
{
	int		i;
	int		bytes = sn.samples * sn.samplebits / 8;
	channel_t	*ch;

	printf ("dump %d %d %d ", paintedtime, soundtime, total_channels);
	put_hex ((const unsigned char *)sn.buffer, bytes);
	for (i = 0 ; i < total_channels ; i++)
	{
		ch = &channels[i];
		printf (" ch %d ", i);
		if (ch->sfx)
			put_hex ((const unsigned char *)ch->sfx->name, strlen (ch->sfx->name));
		else
			printf ("-");
		printf (" %d %d %d %d %d %d %d %d ", ch->leftvol, ch->rightvol, ch->end, ch->pos,
			ch->looping, ch->entnum, ch->entchannel, ch->master_vol);
		put_bits (ch->dist_mult);
		printf (" ");
		put_bits (ch->origin[0]);
		printf (" ");
		put_bits (ch->origin[1]);
		printf (" ");
		put_bits (ch->origin[2]);
	}
}

/* a hex string decoded into a new buffer (the sound file's bytes) */
static unsigned char *hex_decode (char *t)
{
	size_t		n = strlen (t) / 2;
	unsigned char	*out = malloc (n ? n : 1);
	size_t		i;

	if (!out)
		exit (5);
	for (i = 0 ; i < n ; i++)
	{
		unsigned int v;

		if (sscanf (t + 2 * i, "%2x", &v) != 1)
		{
			fprintf (stderr, "sound harness: bad hex\n");
			exit (4);
		}
		out[i] = (unsigned char)v;
	}
	return out;
}

/* ---- one case ---- */

static void run_case (char *line)
{
	char	*op;

	cur = line;
	/* the group token */
	next_tok ();
	register_cvars ();
	/* the search path: one directory, whose files are the case's sfx lines */
	COM_AddGameDirectory ("/virtual");
	for (;;)
	{
		while (*cur == ' ')
			cur++;
		if (!*cur)
			break;
		op = next_tok ();

		if (!strcmp (op, "seed"))
		{
			srand ((unsigned int)tok_int ());
		}
		else if (!strcmp (op, "set"))
		{
			cvar_t *v = cvar_named (next_tok ());
			v->value = tok_float ();
		}
		else if (!strcmp (op, "sfx"))
		{
			char	path[MAX_QPATH + 8];
			char	*name = tok_name ();
			char	*t = next_tok ();

			/* the bytes live until the end of the case (the child process) */
			if (!strcmp (t, "-"))
				continue;	/* no file: the lookup fails */
			snprintf (path, sizeof (path), "sound/%s", name);
			Sound_VirtualAdd (path, hex_decode (t), (int)(strlen (t) / 2));
		}
		else if (!strcmp (op, "cfg"))
		{
			sndcfg_speed = tok_int ();
			sndcfg_bits = tok_int ();
			sndcfg_channels = tok_int ();
			sndcfg_samples = tok_int ();
			snd_initialized = true;
			S_Startup ();
			SND_InitScaletable ();
			known_sfx = Hunk_AllocName (512 * sizeof (sfx_t), "sfx_t");
			num_sfx = 0;
			S_StopAllSounds (true);
		}
		else if (!strcmp (op, "precache"))
		{
			S_PrecacheSound (tok_name ());
		}
		else if (!strcmp (op, "start"))
		{
			int		ent = tok_int ();
			int		chan = tok_int ();
			sfx_t	*sfx = S_PrecacheSound (tok_name ());
			vec3_t	origin;
			float	vol, att;

			origin[0] = tok_float ();
			origin[1] = tok_float ();
			origin[2] = tok_float ();
			vol = tok_float ();
			att = tok_float ();
			S_StartSound (ent, chan, sfx, origin, vol, att);
		}
		else if (!strcmp (op, "static"))
		{
			sfx_t	*sfx = S_PrecacheSound (tok_name ());
			vec3_t	origin;
			float	vol, att;

			origin[0] = tok_float ();
			origin[1] = tok_float ();
			origin[2] = tok_float ();
			vol = tok_float ();
			att = tok_float ();
			S_StaticSound (sfx, origin, vol, att);
		}
		else if (!strcmp (op, "local"))
		{
			S_LocalSound (tok_name ());
		}
		else if (!strcmp (op, "stop"))
		{
			int ent = tok_int ();
			int chan = tok_int ();

			S_StopSound (ent, chan);
		}
		else if (!strcmp (op, "stopall"))
		{
			S_StopAllSounds ((qboolean)tok_int ());
		}
		else if (!strcmp (op, "clear"))
		{
			S_ClearBuffer ();
		}
		else if (!strcmp (op, "viewentity"))
		{
			cl.viewentity = tok_int ();
		}
		else if (!strcmp (op, "block"))
		{
			snd_blocked = tok_int ();
		}
		else if (!strcmp (op, "pos"))
		{
			sn.samplepos = tok_int ();
		}
		else if (!strcmp (op, "update"))
		{
			vec3_t	o, f, r, u;
			int		i;

			for (i = 0 ; i < 3 ; i++)
				o[i] = tok_float ();
			for (i = 0 ; i < 3 ; i++)
				f[i] = tok_float ();
			for (i = 0 ; i < 3 ; i++)
				r[i] = tok_float ();
			for (i = 0 ; i < 3 ; i++)
				u[i] = tok_float ();
			S_Update (o, f, r, u);
		}
		else if (!strcmp (op, "extra"))
		{
			S_ExtraUpdate ();
		}
		else if (!strcmp (op, "dump"))
		{
			dump_state ();
		}
		else
		{
			fprintf (stderr, "sound harness: unknown op %s\n", op);
			exit (4);
		}
	}
}

int main (void)
{
	static char	line[MAX_CASE];

	/* the byte-order function pointers, as COM_Init sets them on a
	   little-endian machine; the WAV reader calls through them */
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
		pid_t	pid;
		int		status = 0;

		if (nl)
			*nl = 0;
		if (!line[0])
			continue;
		fflush (stdout);
		pid = fork ();
		if (pid < 0)
		{
			fprintf (stderr, "sound harness: fork failed\n");
			return 5;
		}
		if (pid == 0)
		{
			char	copy[MAX_CASE];

			/* the child owns a copy of the line: the tokenizer writes into it */
			strcpy (copy, line);
			run_case (copy);
			fflush (stdout);
			_exit (0);
		}
		waitpid (pid, &status, 0);
		if (!WIFEXITED (status) || WEXITSTATUS (status) != 0)
			printf ("status %d", WIFEXITED (status) ? WEXITSTATUS (status) : -1);
		printf ("\n");
		fflush (stdout);
	}
	return 0;
}
