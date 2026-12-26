#include "BreakableProp.h"
#include "Components/StaticMeshComponent.h"

ABreakableProp::ABreakableProp()
{
    // Event-driven: avoids idle per-frame Tick overhead.
    PrimaryActorTick.bCanEverTick = false;
    Mesh = CreateDefaultSubobject<UStaticMeshComponent>(TEXT("Mesh"));
    RootComponent = Mesh;
    Mesh->SetSimulatePhysics(true);
    Mesh->SetCollisionProfileName(TEXT("PhysicsActor"));
}

void ABreakableProp::ApplyBulletImpact(const FVector& HitPoint, const FVector& ShotDir, float Damage)
{
    if (bBroken || Damage <= 0.0f)
    {
        return;
    }
    if (Mesh)
    {
        Mesh->AddImpulseAtLocation(ShotDir.GetSafeNormal() * ImpulseScale * Damage, HitPoint);
    }
    Health -= Damage;
    if (Health <= 0.0f)
    {
        Shatter(HitPoint);
    }
}

void ABreakableProp::Shatter(const FVector& HitPoint)
{
    if (bBroken)
    {
        return;
    }
    bBroken = true;
    // Replace with pooled debris chunks / Geometry Collection / Niagara burst.
    SetLifeSpan(0.05f);
}
