using UnityEngine;

/// Shootable, Movable & Breakable Prop for Unity Shooting Games.
/// Uses real Rigidbody physics, knockback impulses, debris TTL, and optional chain explosions.
[RequireComponent(typeof(Rigidbody))]
public class BreakableProp : MonoBehaviour
{
    public float maxHp = 35f;
    public bool isExplosive = false;
    public float explosionRadius = 5.5f;
    public float explosionForce = 550f;
    public GameObject[] fractureChunks;
    public float debrisTtl = 5f;

    private float _hp;
    private bool _broken;
    private Rigidbody _rb;

    void Awake()
    {
        _hp = maxHp;
        _rb = GetComponent<Rigidbody>();
        _rb.sleepThreshold = 0.08f;
    }

    public void OnBulletHit(float damage, Vector3 hitPos, Vector3 hitDir, float impulse = 7f)
    {
        if (_broken) return;
        _rb.AddForceAtPosition(hitDir.normalized * impulse, hitPos, ForceMode.Impulse);
        _hp -= damage;
        if (_hp <= 0f) Shatter(hitPos, hitDir);
    }

    void Shatter(Vector3 hitPos, Vector3 hitDir)
    {
        if (_broken) return;
        _broken = true;

        if (isExplosive)
        {
            Collider[] cols = Physics.OverlapSphere(hitPos, explosionRadius);
            float safeRadius = Mathf.Max(0.01f, explosionRadius);
            foreach (var c in cols)
            {
                if (c.attachedRigidbody == _rb || c.gameObject == gameObject) continue;
                Rigidbody crb = c.attachedRigidbody;
                if (crb != null) crb.AddExplosionForce(explosionForce, hitPos, safeRadius, 1.2f);
                var bp = c.GetComponentInParent<BreakableProp>();
                if (bp != null && bp != this)
                {
                    Vector3 delta = c.transform.position - hitPos;
                    float falloff = Mathf.Clamp01(1f - delta.magnitude / safeRadius);
                    bp.OnBulletHit(85f * falloff, c.transform.position, delta.normalized, 0f);
                }
            }
        }

        if (fractureChunks != null)
        {
            foreach (var chunk in fractureChunks)
            {
                if (chunk == null) continue;
                chunk.transform.SetParent(null);
                chunk.SetActive(true);
                var crb = chunk.GetComponent<Rigidbody>() ?? chunk.AddComponent<Rigidbody>();
                crb.AddForce(hitDir.normalized * Random.Range(2f, 6f) + Random.insideUnitSphere * 3f + Vector3.up * 2f, ForceMode.Impulse);
                Destroy(chunk, debrisTtl);
            }
        }
        Destroy(gameObject);
    }
}
